mod filter;
mod state;

use std::{
    ffi::OsStr,
    fs::File,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
    time::Instant,
};

use crate::{
    cli::ingest::{
        filter::{IngestFilter, MatchingExtFilter},
        state::IngestState,
    },
    io::{DirBalancer, DirPath, FilePath},
    mitm::{
        Request, Response,
        storage::{
            Storage,
            symbols::{Id, SymbolResult},
        },
    },
    thread::{Semaphore, scopes},
};

use mem_dbg::MemSize;

type IoError = std::io::Error;

pub(crate) fn cli_ingest(dir: Vec<PathBuf>) {
    let dirs = dir
        .into_iter()
        .map(DirPath::try_from)
        .collect::<Result<Vec<DirPath>, Result<FilePath, IoError>>>()
        .expect("failed to open dir path");

    let thread_count = match std::thread::available_parallelism() {
        Ok(count) => count.get(),
        Err(err) => {
            eprintln!("failed to read available_parallelism: {}", err);
            1
        }
    };

    do_ingest(thread_count, dirs);
}

struct IngestController<F> {
    dir_semaphore: Semaphore<DirPath>,
    filter: F,
}
impl<F: IngestFilter> IngestController<F> {
    pub fn new(dir_semaphore: Semaphore<DirPath>, filter: F) -> Self {
        Self {
            dir_semaphore,
            filter,
        }
    }

    pub fn run_ingest(&self, task_id: u64) -> IngestState {
        let balancer = DirBalancer::new(self.dir_semaphore.clone());

        let mut state = IngestState::new(task_id, balancer);

        while let Some(entry) = {
            let start = Instant::now();
            let file = state.dir_balancer.next();
            state.timing.file_discovery += Instant::now().duration_since(start);
            file
        } {
            // TODO: aggregate errors
            let entry = entry.unwrap();
            if self.filter.test_file(&entry).unwrap() {
                process_file(entry.path(), &mut state);
            }
        }
        state
    }
}

fn do_ingest(thread_count: usize, dirs: Vec<DirPath>) {
    let start_time = Instant::now();

    let mut semaphore = Semaphore::with_channel(crossbeam_channel::bounded(1024));
    semaphore.set_count(Some(thread_count));

    for dir in dirs {
        semaphore.try_send(dir).unwrap();
    }

    let ingest = &IngestController::new(semaphore, MatchingExtFilter::new("req".into()));

    let state_list: Vec<IngestState> = scopes::scope_map((0..thread_count).map(|id| {
        move || {
            let state = ingest.run_ingest(id as u64);
            println!(
                "worker finished: {} cap",
                state.dir_balancer.deque.capacity()
            );
            state
        }
    }))
    .expect("scope thread panicked");

    println!(
        "worker duration: {:?}",
        Instant::now().duration_since(start_time)
    );
    println!("state count: {}", state_list.len());

    let merge_start_time = Instant::now();
    let mut final_state = IngestState::new(thread_count as u64, DirBalancer::empty());

    for state in state_list {
        print_storage(&state.storage);
        println!("time: {:?}", state.timing);

        final_state.append(&state).unwrap();
        println!();
    }

    println!(
        "merge duration: {:?}",
        Instant::now().duration_since(merge_start_time)
    );

    print_storage(&final_state.storage);
    println!();

    println!("req count: {}", final_state.req_list.len());
    println!(
        "req total size: {}kiB ({}GiB)",
        final_state.req_total_byte_len / 1000,
        (final_state.req_total_byte_len / 10_000_000) as f64 / 100.0,
    );
    println!(
        "req list size: {}kiB",
        (final_state.req_list.len() * size_of::<Request>()) / 1000
    );
    println!();

    println!("resp count: {}", final_state.resp_list.len());
    println!(
        "resp total size: {}kiB ({}GiB)",
        final_state.resp_total_byte_len / 1000,
        (final_state.resp_total_byte_len / 10_000_000) as f64 / 100.0,
    );
    println!(
        "resp list size: {}kiB",
        (final_state.resp_list.len() * size_of::<Response>()) / 1000
    );
    println!();

    println!("total time: {:#?}", final_state.timing);
}

fn process_file(path: &Path, state: &mut IngestState) {
    let storage = &mut state.storage;
    let file_buf = &mut state.file_buf;
    let buffers = &mut state.buffers;
    let mut tape = state.tape.take().unwrap();

    let open_start = Instant::now();
    let mut req_file = File::open(path).expect("req file open error");
    state.timing.req.open += Instant::now().duration_since(open_start);

    let read_start = Instant::now();
    req_file.read_to_end(file_buf).expect("req file read error");
    state.req_total_byte_len += file_buf.len() as u64;
    state.timing.req.read += Instant::now().duration_since(read_start);

    let json_start = Instant::now();
    simd_json::fill_tape(file_buf, buffers, &mut tape).expect("req json parse error");
    state.timing.req.json += Instant::now().duration_since(json_start);

    let parse_start = Instant::now();
    let path_stem = path.file_stem().and_then(OsStr::to_str).expect("no stem");
    let uuid = simd_utils::hex::parse_uuid(path_stem.as_bytes()).expect("manual uuid error");
    // TODO: move to tests
    //let uuid_str = format!("{:032X}", uuid.to_be());
    //let parse2 = simd_utils::hex::parse_uuid(&uuid_str.as_bytes()).expect("test uuid error");
    //assert_eq!(uuid, parse2);

    use SymbolResult;
    let id: Id = match storage.try_intern(uuid) {
        SymbolResult::Ok { key } => key.unwrap(),
        SymbolResult::Occupied { value, .. } => panic!("duplicate uuid: {:X}", value),
        SymbolResult::Err { value, inner } => {
            panic!("failed to intern uuid {:X}: {:?}", value, inner)
        }
    };

    let req_object = tape.as_value().as_object().expect("not req object");
    let request = Request::from_object(id.clone(), &req_object, storage).expect("req parse error");
    state.req_list.push(request);

    tape = tape.reset();
    file_buf.clear();
    state.timing.req.parse += Instant::now().duration_since(parse_start);

    if state.req_list.len() % 50000 == 0 {
        println!("{} requests...", state.req_list.len());
    }

    let open_start = Instant::now();
    let resp_file = File::open(path.with_extension("resp"));
    state.timing.resp.open += Instant::now().duration_since(open_start);
    match resp_file {
        Ok(mut resp_file) => {
            let read_start = Instant::now();
            resp_file
                .read_to_end(file_buf)
                .expect("resp file read error");
            state.resp_total_byte_len += file_buf.len() as u64;
            state.timing.resp.read += Instant::now().duration_since(read_start);

            let json_start = Instant::now();
            simd_json::fill_tape(file_buf, buffers, &mut tape).expect("resp json parse error");
            state.timing.resp.json += Instant::now().duration_since(json_start);

            let parse_start = Instant::now();
            let object = tape.as_value().as_object().expect("not resp object");
            let response = Response::from_object(id, &object, storage).expect("resp parse error");
            state.resp_list.push(response.clone());

            tape = tape.reset();
            file_buf.clear();
            state.timing.resp.parse += Instant::now().duration_since(parse_start);

            /*
            if response.headers.content_type.as_ref().is_some_and(|ty| {
                storage.mime_type.resolve(ty).is_some_and(|ty| {
                    let ty = ty.to_ascii_lowercase();
                    ty.starts_with("application/json")
                })
            }) {
                match File::open(path.with_extension("body")) {
                    Ok(mut body_file) => {
                        body_file
                            .read_to_end(&mut file_buf)
                            .expect("body file read error");
                        body_total_byte_len += file_buf.len() as u64;
                        body_count += 1;

                        file_buf.clear();
                    }
                    Err(err) if err.kind() == ErrorKind::NotFound => {}
                    Err(err) => {
                        println!("body file open error: {}", err)
                    }
                }
            }
            */
        }
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => {
            println!("resp file open error: {}", err)
        }
    }

    state.tape = Some(tape.reset());
}

fn print_storage(storage: &Storage) {
    println!(
        "storage size: {}kiB / {}kiB",
        storage.mem_size(mem_dbg::SizeFlags::empty()) / 1000,
        storage.mem_size(mem_dbg::SizeFlags::CAPACITY) / 1000,
    );
    println!("host count: {}", storage.authority.len());
    println!("path count: {}", storage.path.len());
    println!("query count: {}", storage.query.len());
    println!("user-agent count: {}", storage.user_agent.len());
    println!("mime-type count: {}", storage.mime_type.len());
}

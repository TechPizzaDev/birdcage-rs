mod filter;
mod state;

use std::{
    ffi::OsStr,
    fs::File,
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

use crate::{
    cli::ingest::{
        filter::{ExtFilter, IngestFilter},
        state::{IngestGroup, IngestState},
    },
    io::{DirBalancer, DirPath, FilePath},
    mitm::{
        Exchange, Request, Response,
        storage::{
            Storage, StorageError,
            symbols::{Id, SymbolResult},
        },
    },
    net::http::Protocol,
    thread::{Semaphore, scopes},
};

use arrow::{
    array::{
        ArrayBuilder, FixedSizeBinaryBuilder, Float32Builder, NullBufferBuilder, PrimitiveBuilder,
        RecordBatch, RecordBatchIterator, RecordBatchReader, StringViewBuilder,
        StructArrayAssembler, StructBuilder, TimestampMicrosecondBuilder, UInt16Builder,
        UInt64Builder,
    },
    datatypes::{DataType, Field, Fields, Schema, SchemaRef, TimeUnit},
    error::ArrowError,
};
use arrow_json::ReaderBuilder;
use mem_dbg::MemSize;
use parquet::{
    arrow::{ArrowSchemaConverter, ArrowWriter, arrow_writer::ArrowRowGroupWriterFactory},
    file::{
        properties::{WriterProperties, WriterPropertiesBuilder, WriterVersion},
        writer::SerializedFileWriter,
    },
};
use simd_json::Tape;

type IoError = std::io::Error;

pub(crate) fn cli_ingest(dir: Vec<PathBuf>) {
    let mut test_data = Vec::new();
    _ = File::open("").unwrap().read_to_end(&mut test_data).unwrap();
    let (test_schema, test_count) =
        arrow_json::reader::infer_json_schema(test_data.as_slice(), None).unwrap();
    let json_schema = Arc::new(test_schema);

    println!("count: {}, schema: {}", test_count, json_schema);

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

    do_ingest(thread_count, dirs, &json_schema);
}

struct IngestController<F1, F2> {
    dir_semaphore: Semaphore<DirPath>,
    req_filter: F1,
    xchg_filter: F2,
}
impl<F1: IngestFilter, F2: IngestFilter> IngestController<F1, F2> {
    pub fn new(dir_semaphore: Semaphore<DirPath>, req_filter: F1, xchg_filter: F2) -> Self {
        Self {
            dir_semaphore,
            req_filter,
            xchg_filter,
        }
    }

    pub fn run_ingest(&self, task_id: u64, json_schema: SchemaRef) -> IngestState {
        let balancer = DirBalancer::new(self.dir_semaphore.clone());

        let json_decoder = ReaderBuilder::new(json_schema)
            .with_batch_size(1024 * 4)
            .build_decoder()
            .unwrap();

        let mut state = IngestState::new(task_id, balancer, json_decoder);

        while let Some(entry) = {
            let start = Instant::now();
            let file = state.dir_balancer.next();
            state.discovery_timing += Instant::now().duration_since(start);
            file
        } {
            // TODO: aggregate errors
            let entry = entry.unwrap();
            let path = entry.path();

            if self.req_filter.test_file(&entry).unwrap() {
                let id = match parse_id(&mut state, path) {
                    Ok(id) => id,
                    Err(err) => continue,
                };
                match process_request_file(path, &mut state) {
                    Ok(pair) => {
                        let index = state.req.list.len();
                        state.req.list.push(pair.request);
                        state.resp.list.push(pair.response);
                        state.pair_id.insert(id, index);
                    }
                    Err(err) => println!("path: {}, err: {:?}", path.display(), err),
                }
            } else if self.xchg_filter.test_file(&entry).unwrap() {
                let id = match parse_id(&mut state, path) {
                    Ok(id) => id,
                    Err(err) => continue,
                };
                match process_exchange_file(path, &mut state) {
                    Ok(xchg) => {
                        let index = state.xchg.list.len();
                        state.xchg.list.push(xchg);
                        state.xchg_id.insert(id, index);
                    }
                    Err(err) => println!("path: {}, err: {:?}", path.display(), err),
                }
            }
        }

        if let Some(batch) = state.json_decoder.flush().unwrap() {
            state.json_batches.push(batch);
        }

        state
    }
}

fn parse_id(state: &mut IngestState, path: &Path) -> Result<Id, ()> {
    use SymbolResult;

    let path_stem = path.file_stem().and_then(OsStr::to_str).expect("no stem");
    let uuid = simd_utils::hex::parse_uuid(path_stem.as_bytes()).expect("manual uuid error");

    match state.storage.try_intern(uuid) {
        SymbolResult::Ok { key } => Ok(key.unwrap()),
        // TODO: store duplicates in some location
        SymbolResult::Occupied { value, key } => {
            let key = key.unwrap();
            println!("duplicate uuid: {:X}", value);

            if let Some(&index) = state.pair_id.get(&key) {
                let path = state.req.list[index]
                    .uri
                    .path
                    .as_ref()
                    .map(|p| state.storage.resolve(p));
                println!("  path: {:?}", path);
            }

            if let Some(&index) = state.xchg_id.get(&key) {
                let path = state.xchg.list[index]
                    .request
                    .uri
                    .path
                    .as_ref()
                    .map(|p| state.storage.resolve(p));
                println!("  path: {:?}", path);
            }

            Err(())
        }
        SymbolResult::Err { value, inner } => {
            panic!("failed to intern uuid {:X}: {:?}", value, inner)
        }
    }
}

fn do_ingest(thread_count: usize, dirs: Vec<DirPath>, json_schema: &SchemaRef) {
    let start_time = Instant::now();

    let mut semaphore = Semaphore::with_channel(crossbeam_channel::bounded(1024));
    semaphore.set_count(Some(thread_count));

    for dir in dirs {
        semaphore.try_send(dir).unwrap();
    }

    let ingest = &IngestController::new(
        semaphore,
        ExtFilter::new("req".into()),
        ExtFilter::new("json".into()),
    );

    let state_list: Vec<IngestState> = scopes::scope_map((0..thread_count).map(|id| {
        move || {
            let state = ingest.run_ingest(id as u64, Arc::clone(json_schema));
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
    let mut final_state = IngestState::new(
        thread_count as u64,
        DirBalancer::empty(),
        ReaderBuilder::new(Arc::new(Schema::empty()))
            .build_decoder()
            .unwrap(),
    );

    for state in state_list {
        print_storage(&state.storage);
        println!("req time: {:#?}", final_state.req.timing);
        println!("resp time: {:#?}", final_state.resp.timing);
        println!("exchange time: {:#?}", final_state.xchg.timing);
        println!("discovery time: {:#?}", final_state.discovery_timing);

        final_state.append(&state).unwrap();
        println!();
    }

    println!(
        "merge duration: {:?}",
        Instant::now().duration_since(merge_start_time)
    );

    print_storage(&final_state.storage);
    println!();

    println!("--- requests ---");
    print_group(&final_state.req);
    println!();

    println!("--- responses ---");
    print_group(&final_state.resp);
    println!();

    println!("--- exchanges ---");
    print_group(&final_state.xchg);
    println!();

    println!("discovery time: {:#?}", final_state.discovery_timing);

    let dump_json = serde_json::to_string_pretty(&final_state.storage).unwrap();
    File::create("storage_dump.json")
        .unwrap()
        .write_all(dump_json.as_bytes())
        .unwrap();

    let veccc = final_state.storage.authority.0.iter_2().collect::<Vec<_>>();
    println!("iter_2 (len {}): {:?}", veccc.len(), veccc);

    println!("final len: {}", final_state.storage.authority.len(),);

    let parsed_storage: Storage = serde_json::from_str(&dump_json).unwrap();
    println!("deser len: {}", parsed_storage.authority.len());

    // # Generic fields

    let time_start_field = Arc::new(Field::new(
        "start",
        DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into())),
        false,
    ));
    let time_len_field = Arc::new(Field::new("len", DataType::Float32, false));
    let time_field = Arc::new(Field::new(
        "time",
        DataType::Struct(Fields::from_iter([
            Arc::clone(&time_start_field),
            Arc::clone(&time_len_field),
        ])),
        false,
    ));

    let http_version_field = Arc::new(Field::new("http_version", DataType::Utf8View, false));
    let http_method_field = Arc::new(Field::new("http_method", DataType::Utf8View, true));
    let protocol_field = Arc::new(Field::new(
        "protocol",
        DataType::Struct(Fields::from_iter([
            Arc::clone(&http_version_field),
            Arc::clone(&http_method_field),
        ])),
        false,
    ));

    let content_type_field = Arc::new(Field::new("content_type", DataType::Utf8View, true));

    // # Request fields

    let authority_field = Arc::new(Field::new("authority", DataType::Utf8View, false));
    let path_field = Arc::new(Field::new("path", DataType::Utf8View, true));
    let query_field = Arc::new(Field::new("query", DataType::Utf8View, true));
    let uri_fields = Fields::from_iter([
        Arc::clone(&authority_field),
        Arc::clone(&path_field),
        Arc::clone(&query_field),
    ]);

    let user_agent_field = Arc::new(Field::new("user_agent", DataType::Utf8View, true));
    let req_headers_field = Arc::new(Field::new(
        "headers",
        DataType::Struct(Fields::from_iter([
            Arc::clone(&content_type_field),
            Arc::clone(&user_agent_field),
        ])),
        false,
    ));
    let uri_field = Arc::new(Field::new("uri", DataType::Struct(uri_fields), false));
    let request_fields = Fields::from_iter([
        Arc::clone(&time_field),
        Arc::clone(&protocol_field),
        Arc::clone(&req_headers_field),
        Arc::clone(&uri_field),
    ]);
    let request_field = Arc::new(Field::new(
        "request",
        DataType::Struct(request_fields),
        false,
    ));

    // # Response fields

    let content_length_field = Arc::new(Field::new("content_length", DataType::UInt64, true));
    let resp_headers_field = Arc::new(Field::new(
        "headers",
        DataType::Struct(Fields::from_iter([
            Arc::clone(&content_type_field),
            Arc::clone(&content_length_field),
        ])),
        false,
    ));
    let status_field = Arc::new(Field::new("status", DataType::UInt16, false));
    let response_fields = Fields::from_iter([
        Arc::clone(&time_field),
        Arc::clone(&protocol_field),
        Arc::clone(&resp_headers_field),
        Arc::clone(&status_field),
    ]);
    let response_field = Arc::new(Field::new(
        "response",
        DataType::Struct(response_fields),
        true,
    ));

    // # Exchange fields + Schema

    let id_field = Arc::new(Field::new("id", DataType::FixedSizeBinary(16), false));
    let schema = Arc::new(Schema::new(Fields::from_iter([
        Arc::clone(&id_field),
        Arc::clone(&request_field),
        Arc::clone(&response_field),
    ])));

    // # Arrow Builders

    let mut id_builder = FixedSizeBinaryBuilder::new(16);

    // time
    let mut req_time_start =
        TimestampMicrosecondBuilder::new().with_data_type(time_start_field.data_type().clone());
    let mut req_time_len = Float32Builder::new();
    // protocol
    let mut req_http_version = StringViewBuilder::new();
    let mut req_http_method = StringViewBuilder::new();
    // headers
    let mut req_content_type = StringViewBuilder::new();
    let mut req_user_agent = StringViewBuilder::new();
    // uri
    let mut req_authority = StringViewBuilder::new();
    let mut req_path = StringViewBuilder::new();
    let mut req_query = StringViewBuilder::new();

    // time
    let mut resp_time_start =
        TimestampMicrosecondBuilder::new().with_data_type(time_start_field.data_type().clone());
    let mut resp_time_len = Float32Builder::new();
    // protocol
    let mut resp_http_version = StringViewBuilder::new();
    let mut resp_http_method = StringViewBuilder::new();
    // headers
    let mut resp_content_type = StringViewBuilder::new();
    let mut resp_content_length = UInt64Builder::new();
    // status
    let mut resp_status = UInt16Builder::new();
    // nullability
    let mut resp_valid = NullBufferBuilder::new(1024);

    let s = &final_state.storage;
    for (xchg_id, &xchg_idx) in final_state.xchg_id.iter() {
        let xchg = &final_state.xchg.list[xchg_idx];
        let xchg_id = s.resolve(xchg_id).unwrap();

        id_builder.append_value(xchg_id.to_be_bytes()).unwrap();

        {
            let req = &xchg.request;
            // time
            req_time_start.append_value(req.time.start_micros() as i64);
            req_time_len.append_value(req.time.len_secs_f32());
            // protocol
            match &req.protocol {
                Protocol::Http { version } => {
                    req_http_version.append_value(version.to_str());
                    req_http_method.append_null();
                }
                Protocol::HttpRequest { version, method } => {
                    req_http_version.append_value(version.to_str());
                    req_http_method.append_value(method.to_str());
                }
            }
            // headers
            req_content_type
                .append_option(req.headers.content_type.as_ref().and_then(|x| s.resolve(x)));
            req_user_agent
                .append_option(req.headers.user_agent.as_ref().and_then(|x| s.resolve(x)));
            // uri
            req_authority.append_option(s.resolve(&req.uri.authority));
            req_path.append_option(req.uri.path.as_ref().and_then(|x| s.resolve(x)));
            req_query.append_option(req.uri.query.as_ref().and_then(|x| s.resolve(x)));
        }

        if let Some(resp) = &xchg.response {
            // time
            resp_time_start.append_value(resp.time.start_micros() as i64);
            resp_time_len.append_value(resp.time.len_secs_f32());
            // protocol
            match &resp.protocol {
                Protocol::Http { version } => {
                    resp_http_version.append_value(version.to_str());
                    resp_http_method.append_null();
                }
                Protocol::HttpRequest { version, method } => {
                    resp_http_version.append_value(version.to_str());
                    resp_http_method.append_value(method.to_str());
                }
            }
            // headers
            resp_content_type.append_option(
                resp.headers
                    .content_type
                    .as_ref()
                    .and_then(|x| s.resolve(x)),
            );
            resp_content_length.append_option(resp.headers.content_length.value());
            // status
            resp_status.append_value(resp.status.as_u16());
            // nullability
            resp_valid.append_non_null();
        } else {
            resp_valid.append_null();
        }
    }

    // # Request assemblers

    let req_time = StructArrayAssembler::new()
        .with_field_ref(time_start_field.clone(), Arc::new(req_time_start.finish()))
        .with_field_ref(time_len_field.clone(), Arc::new(req_time_len.finish()))
        .build()
        .unwrap();

    let req_protocol = StructArrayAssembler::new()
        .with_field_ref(
            http_version_field.clone(),
            Arc::new(req_http_version.finish()),
        )
        .with_field_ref(
            http_method_field.clone(),
            Arc::new(req_http_method.finish()),
        )
        .build()
        .unwrap();

    let req_headers = StructArrayAssembler::new()
        .with_field_ref(
            content_type_field.clone(),
            Arc::new(req_content_type.finish()),
        )
        .with_field_ref(user_agent_field, Arc::new(req_user_agent.finish()))
        .build()
        .unwrap();

    let req_uri = StructArrayAssembler::new()
        .with_field_ref(authority_field, Arc::new(req_authority.finish()))
        .with_field_ref(path_field, Arc::new(req_path.finish()))
        .with_field_ref(query_field, Arc::new(req_query.finish()))
        .build()
        .unwrap();

    let req_array = StructArrayAssembler::new()
        .with_field_ref(time_field.clone(), Arc::new(req_time))
        .with_field_ref(protocol_field.clone(), Arc::new(req_protocol))
        .with_field_ref(req_headers_field, Arc::new(req_headers))
        .with_field_ref(uri_field, Arc::new(req_uri))
        .build()
        .unwrap();

    // # Response assemblers

    let resp_time = StructArrayAssembler::new()
        .with_field_ref(time_start_field, Arc::new(resp_time_start.finish()))
        .with_field_ref(time_len_field, Arc::new(resp_time_len.finish()))
        .build()
        .unwrap();

    let resp_protocol = StructArrayAssembler::new()
        .with_field_ref(http_version_field, Arc::new(resp_http_version.finish()))
        .with_field_ref(http_method_field, Arc::new(resp_http_method.finish()))
        .build()
        .unwrap();

    let resp_headers = StructArrayAssembler::new()
        .with_field_ref(content_type_field, Arc::new(resp_content_type.finish()))
        .with_field_ref(content_length_field, Arc::new(resp_content_length.finish()))
        .build()
        .unwrap();

    let resp_assembler = StructArrayAssembler::new()
        .with_field_ref(time_field, Arc::new(resp_time))
        .with_field_ref(protocol_field, Arc::new(resp_protocol))
        .with_field_ref(resp_headers_field, Arc::new(resp_headers))
        .with_field_ref(status_field, Arc::new(resp_status.finish()));

    let resp_array = if let Some(resp_nulls) = resp_valid.finish() {
        resp_assembler.with_nulls(resp_nulls)
    } else {
        resp_assembler
    }
    .build()
    .unwrap();

    // # Final RecordBatch builder

    let batch = RecordBatch::try_new(
        schema,
        vec![
            Arc::new(id_builder.finish()),
            Arc::new(req_array),
            Arc::new(resp_array),
        ],
    )
    .unwrap();

    let schema = batch.schema();
    println!("schema: {}", schema);

    let props = WriterPropertiesBuilder::default()
        .set_writer_version(WriterVersion::PARQUET_2_0)
        //.set_column_dictionary_enabled("request.time.start".into(), false)
        //.set_column_dictionary_enabled("request.time.len".into(), false)
        //.set_column_encoding("request.time.start".into(), parquet::basic::Encoding::DELTA_BINARY_PACKED)
        //.set_column_encoding("request.time.len".into(), parquet::basic::Encoding::ALP)
        .build();

    let file = File::create("storage_dump.parquet").unwrap();
    let mut writer = ArrowWriter::try_new(file, schema, Some(props.clone())).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();

    let file_auto = File::create("storage_dump_auto.parquet").unwrap();
    let mut writer_auto =
        ArrowWriter::try_new(file_auto, Arc::clone(json_schema), Some(props)).unwrap();
    for b in final_state.json_batches {
        writer_auto.write(&b).unwrap();
    }
    writer_auto.close().unwrap();
}

fn print_group<T>(group: &IngestGroup<T>) {
    println!("count: {}", group.list.len());
    println!(
        "total size: {}kiB ({}GiB)",
        group.total_byte_len / 1000,
        (group.total_byte_len / 10_000_000) as f64 / 100.0,
    );
    println!(
        "list size: {}kiB",
        (group.list.len() * size_of::<Request>()) / 1000
    );
    println!("time: {:#?}", group.timing);
}

#[derive(Debug)]
enum ProcessError {
    NoRequest,
    JsonParse(simd_json::Error),
    Storage(StorageError),
}
impl From<StorageError> for ProcessError {
    fn from(value: StorageError) -> Self {
        ProcessError::Storage(value)
    }
}

fn process_request_file(path: &Path, state: &mut IngestState) -> Result<Exchange, ProcessError> {
    let storage = &mut state.storage;
    let file_buf = &mut state.file_buf;
    let buffers = &mut state.buffers;
    let mut tape = state.tape.take().unwrap_or_else(Tape::null);

    let open_start = Instant::now();
    let mut req_file = File::open(path).expect("req file open error");
    state.req.timing.open += Instant::now().duration_since(open_start);

    let read_start = Instant::now();
    file_buf.clear();
    req_file.read_to_end(file_buf).expect("req file read error");
    state.req.total_byte_len += file_buf.len() as u64;
    state.req.timing.read += Instant::now().duration_since(read_start);

    let json_start = Instant::now();
    simd_json::fill_tape(file_buf, buffers, &mut tape).expect("req json parse error");
    state.req.timing.json += Instant::now().duration_since(json_start);

    let parse_start = Instant::now();
    let req_object = tape.as_value().as_object().expect("not req object");
    let request = Request::from_object(&req_object, storage).expect("req parse error");

    tape = tape.reset();
    file_buf.clear();
    state.req.timing.parse += Instant::now().duration_since(parse_start);

    if !state.req.list.is_empty() && state.req.list.len() % 50000 == 0 {
        println!("{} requests...", state.req.list.len());
    }

    let open_start = Instant::now();
    let resp_file = File::open(path.with_extension("resp"));
    state.resp.timing.open += Instant::now().duration_since(open_start);
    let response = match resp_file {
        Ok(mut resp_file) => {
            let read_start = Instant::now();
            resp_file
                .read_to_end(file_buf)
                .expect("resp file read error");
            state.resp.total_byte_len += file_buf.len() as u64;
            state.resp.timing.read += Instant::now().duration_since(read_start);

            let json_start = Instant::now();
            simd_json::fill_tape(file_buf, buffers, &mut tape).expect("resp json parse error");
            state.resp.timing.json += Instant::now().duration_since(json_start);

            let parse_start = Instant::now();
            let object = tape.as_value().as_object().expect("not resp object");
            let response = Response::from_object(&object, storage).expect("resp parse error");

            tape = tape.reset();
            file_buf.clear();
            state.resp.timing.parse += Instant::now().duration_since(parse_start);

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

            Some(response)
        }
        Err(err) if err.kind() == ErrorKind::NotFound => None,
        Err(err) => {
            println!("resp file open error: {}", err);
            None
        }
    };

    state.tape = Some(tape.reset());
    Ok(Exchange { request, response })
}

fn process_exchange_file(path: &Path, state: &mut IngestState) -> Result<Exchange, ProcessError> {
    let storage = &mut state.storage;
    let file_buf = &mut state.file_buf;
    let buffers = &mut state.buffers;
    let xchg = &mut state.xchg;
    let mut tape = state.tape.take().unwrap_or_else(Tape::null);

    let open_start = Instant::now();

    let mut xchg_file = File::open(path).expect("xchg file open error");
    xchg.timing.open += Instant::now().duration_since(open_start);

    let read_start = Instant::now();
    file_buf.clear();
    xchg_file
        .read_to_end(file_buf)
        .expect("xchg file read error");
    xchg.total_byte_len += file_buf.len() as u64;
    xchg.timing.read += Instant::now().duration_since(read_start);

    let arrow_start = Instant::now();
    let mut decode_buf = file_buf.as_slice();
    while !decode_buf.is_empty() {
        let n = state.json_decoder.decode(decode_buf).unwrap();
        decode_buf = &decode_buf[n..];
        if !decode_buf.is_empty() {
            if let Some(batch) = state.json_decoder.flush().unwrap() {
                state.json_batches.push(batch);
            }
        }
    }
    xchg.timing.arrow += Instant::now().duration_since(arrow_start);

    let json_start = Instant::now();
    if let Err(err) = simd_json::fill_tape(file_buf, buffers, &mut tape) {
        let end = (err.index() + 10).min(file_buf.len());
        if let Some(range) = file_buf.get(err.index().saturating_sub(10)..end) {
            println!("json error slice: {:?}", str::from_utf8(range));
        }
        return Err(ProcessError::JsonParse(err));
    }
    xchg.timing.json += Instant::now().duration_since(json_start);

    let parse_start = Instant::now();

    let xchg_object = tape.as_value().as_object().expect("not xchg object");

    let req_object = xchg_object
        .get("request")
        .and_then(|x| x.as_object())
        .ok_or(ProcessError::NoRequest)?;
    let request = Request::from_object(&req_object, storage)?;

    let response = xchg_object
        .get("response")
        .and_then(|x| x.as_object())
        .map(|resp_object| Response::from_object(&resp_object, storage))
        .transpose()?;

    xchg.timing.parse += Instant::now().duration_since(parse_start);

    if !xchg.list.is_empty() && xchg.list.len() % 50000 == 0 {
        println!("[{:<2}] {} exchanges...", state.task_id, xchg.list.len());
    }

    state.tape = Some(tape.reset());
    Ok(Exchange { request, response })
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

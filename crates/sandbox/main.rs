use std::{
    fs::File,
    io::{Cursor, ErrorKind, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::SystemTime,
};

use glob::glob;

use hashbrown::{HashMap, hash_map};
use image::{DynamicImage, ImageDecoder, ImageReader, Pixel, RgbaImage};
use rayon::iter::{ParallelBridge, ParallelIterator};

#[derive(Eq, Hash, PartialEq)]
struct Key(u64, blake3::Hash);

fn load(path: PathBuf) -> Result<RgbaImage, image::ImageError> {
    let image = ImageReader::open(path)?.with_guessed_format()?.decode()?;
    let pixels = image.into_rgba8();
    Ok(pixels)
}

#[derive(Clone, Debug, Default)]
struct State {
    buf: Vec<u8>,
    hasher: blake3::Hasher,
}

fn main() {
    let base_dir = "";
    let target_dir = "";

    let duplicate_count = AtomicU64::default();
    let duplicate_map: Mutex<HashMap<Key, SystemTime>> = Mutex::default();

    glob(&format!("{}/**/*.body", base_dir))
        .expect("glob pattern error")
        .enumerate()
        .par_bridge()
        .for_each_with(State::default(), |state, (entry_index, entry)| {
            let path = match entry {
                Ok(path) => path,
                Err(err) => {
                    println!("file glob error: {:?}", err);
                    return;
                }
            };

            if (entry_index + 1) % 10000 == 0 {
                println!(
                    "{} hashes, {} keys...",
                    (entry_index + 1),
                    duplicate_count.load(Ordering::Relaxed)
                );
            }

            let mut file = File::open(&path).expect("image file open error");
            let meta = file.metadata().expect("meta read error");
            //let len = file.seek(std::io::SeekFrom::End(0)).expect("seek to end");
            //file.seek(std::io::SeekFrom::Start(0))
            //    .expect("seek to start");

            let buf = &mut state.buf;
            buf.clear();
            file.read_to_end(buf).expect("file read error");

            let hasher = &mut state.hasher;
            hasher.reset();
            hasher.update(&buf);

            let modified_time = meta.modified().expect("modified read error");

            let key = Key(hasher.count(), hasher.finalize());
            match duplicate_map.lock().unwrap().entry(key) {
                hash_map::Entry::Occupied(mut occupied) => {
                    if &modified_time > occupied.get() {
                        occupied.insert(modified_time);
                    } else {
                        return;
                    }
                }
                hash_map::Entry::Vacant(vacant) => {
                    vacant.insert(modified_time);
                    duplicate_count.fetch_add(1, Ordering::Relaxed);
                }
            };

            let decoder = match image::ImageReader::new(Cursor::new(buf.as_slice()))
                .with_guessed_format()
                .expect("image format guess error")
                .into_decoder()
            {
                Ok(t) => t,
                Err(err) => {
                    println!("{:?}", err);
                    return;
                }
            };

            let (w, h) = decoder.dimensions();
            let ratio = (w as f32) / (h as f32);
            if ratio >= 1.0 {
                return;
            }

            let img = DynamicImage::from_decoder(decoder).expect("image decode error");
            let img = img.into_rgba8();
            //let (w, h) = img.dimensions();

            //let mut img_histogram = make_histogram(&quant_attr, &img).expect("img histogram");
            //let mut img_quant = img_histogram.quantize(&quant_attr).expect("img quantize");
            //let img_palette = Palette::from(&mut img_quant); //quantize(img.as_pixels(), 128);
            //let img_colors = img_palette.colors.as_slice();
            //
            //let sim = similarity(ref_colors, img_colors);

            /*
            if sim >= 0.15 {
                println!("dist for {}: {:?}", path.display(), sim);

                let name = path.file_name().unwrap();
                let link = PathBuf::from(target_dir)
                    .join((sim * 10.).to_string() + "_" + &name.to_string_lossy());

                make_link(&path, &link, false);
            }
            */

            //let palette = quant_result
            //    .remapped(&mut qimage)
            //    .expect("remap to palette");
            //println!("palette: {:?}, bitmap: {:?}", palette.0, palette.1);

            let mut sum_red = 0u64;
            let mut sum_magenta = 0u64;

            let mut sum_bright = 0u64;
            let mut sum_dark = 0u64;
            for (_x, _y, px) in img.enumerate_pixels() {
                let rgba = px.to_rgba().0;
                let (r, g, b, _a) = (rgba[0], rgba[1], rgba[2], rgba[3]);

                let luma = px.to_luma_alpha().0;
                let l = (luma[0] as f32 / 255.) * (luma[1] as f32 / 255.);

                //if l >= 220. / 255. {
                //    sum_bright += 1;
                //}
                //if l <= 127. / 255. {
                //    sum_dark += 1;
                //}

                if r > 150 && g < 50 && b < 50 {
                    sum_red += 1;
                }
                if r > 200 && g < 50 && b > 200 {
                    sum_magenta += 1;
                }
                if l >= 0.95 {
                    sum_bright += 1;
                }
            }

            let px_count = (w as u64 * h as u64) as f64;

            //if sum_bright as f64 >= px_count * 0.5 && sum_dark as f64 >= px_count * 0.1
            {
                if (sum_red >= 100 && sum_red <= 25000)
                    && (sum_magenta >= 100 && sum_magenta <= 2000)
                    && sum_bright >= 100
                {
                    println!("passed: {}", path.to_string_lossy());

                    let name = path.file_name().unwrap();
                    let link = PathBuf::from(target_dir).join(name);
                    make_link(&path, &link, false);
                }
            }
        });
}

fn make_link(original: &Path, link: &Path, overwrite: bool) {
    match std::fs::hard_link(original, link) {
        Ok(_) => (),
        Err(err) if overwrite && err.kind() == ErrorKind::AlreadyExists => {
            std::fs::remove_file(link).expect("remove file error");
            match std::fs::hard_link(original, link) {
                Ok(_) => (),
                Err(err) => fail(err),
            }
        }
        Err(err) => fail(err),
    }

    fn fail(err: std::io::Error) {
        panic!("make link failed: {err:?}")
    }
}

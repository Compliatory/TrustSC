use std::path::Path;
use std::process;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [command, manual, capture_dir, out_dir] = args.as_slice() else {
        usage();
    };
    if command != "generate" {
        usage();
    }
    match trustsc_manual_gen::generate(Path::new(manual), Path::new(capture_dir), Path::new(out_dir))
    {
        Ok(summary) => println!(
            "generated manual locales={} sections={} images={} out={out_dir}",
            summary.locales, summary.sections, summary.images
        ),
        Err(error) => {
            eprintln!("{error}");
            process::exit(1);
        }
    }
}

fn usage() -> ! {
    eprintln!("usage: trustsc-manual-gen generate <manual.toml> <capture-dir> <out-dir>");
    process::exit(2);
}

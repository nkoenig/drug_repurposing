//! Print this program's TM-align result for two PDB files, for comparing
//! with `foldseek easy-search --alignment-type 1`.
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (q, t) = (
        std::path::Path::new(&args[1]),
        std::path::Path::new(&args[2]),
    );
    match dr_sources::tm_align::align_files(q, t) {
        Ok(a) => println!(
            "{:.4}\t{:.4}\t{:.4}\t{}\t{}\t{}\t{:?}\t{:?}",
            a.tm_aligned,
            a.tm_query,
            a.tm_target,
            a.aligned,
            a.query_len,
            a.target_len,
            a.query_range,
            a.target_range
        ),
        Err(e) => println!("ERR {e}"),
    }
}

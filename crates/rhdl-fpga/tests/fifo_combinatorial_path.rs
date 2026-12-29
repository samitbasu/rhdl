//! The FIFOs in `fifo` have combinatorial paths, such as from `next` on the read
//! side to `full` on the write side.  The ones in `fifo_ng` were written to avoid
//! them.  The report shows only the shortest path in the circuit.
use rhdl::prelude::*;
use rhdl_fpga::{fifo, fifo_ng};

fn report(err: &miette::Report) -> String {
    let handler =
        miette::GraphicalReportHandler::new_themed(miette::GraphicalTheme::unicode_nocolor());
    let mut msg = String::new();
    handler.render_report(&mut msg, err.as_ref()).unwrap();
    let repo = std::fs::canonicalize(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).unwrap();
    sort_files(&msg.replace(repo.to_str().unwrap(), "<repo>"))
}

/// The report lists files in the order of a hash of their kernels' `TypeId`s,
/// which can differ between builds.  Put them in order of file name instead.
fn sort_files(report: &str) -> String {
    let end = "╰────\n";
    let (title, rest) = report.split_once('\n').unwrap();
    let (files, help) = rest.rsplit_once(end).unwrap();
    let mut files = files.split(end).collect::<Vec<_>>();
    files.sort_unstable();
    let files = files.iter().map(|file| format!("{file}{end}"));
    format!("{title}\n{}{help}", files.collect::<String>())
}

#[test]
fn the_old_fifo_has_a_path() {
    let uut = fifo::synchronous::SyncFIFO::<b8, 3>::default();
    let err = drc::no_combinatorial_paths(&uut).unwrap_err();
    expect_test::expect_file!["fifo_combinatorial_path.expect"].assert_eq(&report(&err));
}

#[test]
fn the_new_fifo_has_no_path() {
    let uut = fifo_ng::synchronous::SyncFIFO::<b8, 3>::default();
    drc::no_combinatorial_paths(&uut).unwrap();
}

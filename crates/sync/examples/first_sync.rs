//! Live first sync against monday.com, for measuring (spends real API calls).
//! cargo run --release -p tuesday-sync --example first_sync -- <board id> [runs] [db path]

use std::{path::PathBuf, sync::Arc};

use monday_api::{Client, HttpTransport, KeychainToken};
use tuesday_store::Store;

fn main() -> anyhow::Result<()> {
    struct Stderr;
    impl log::Log for Stderr {
        fn enabled(&self, _: &log::Metadata) -> bool {
            true
        }
        fn log(&self, r: &log::Record) {
            if r.target().starts_with("tuesday") || r.target().starts_with("monday") {
                eprintln!(
                    "[{:.3}] {} {}",
                    START.elapsed().as_secs_f64(),
                    r.target(),
                    r.args()
                )
            }
        }
        fn flush(&self) {}
    }
    static START: std::sync::LazyLock<std::time::Instant> =
        std::sync::LazyLock::new(std::time::Instant::now);
    let _ = *START;
    log::set_logger(Box::leak(Box::new(Stderr))).ok();
    log::set_max_level(log::LevelFilter::Debug);
    let args: Vec<String> = std::env::args().collect();
    let board: u64 = args.get(1).expect("board id").parse()?;
    let runs: usize = args.get(2).map(|r| r.parse()).transpose()?.unwrap_or(1);
    let path = args
        .get(3)
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("tuesday-first-sync/t.db"));
    let store = Arc::new(Store::open(&path)?);
    let client = Client::new(
        Arc::new(HttpTransport::new().map_err(anyhow::Error::msg)?),
        Arc::new(KeychainToken::new()),
        store.clone(),
    );
    let before = store.calls_today()?.calls;
    let t = std::time::Instant::now();
    futures::executor::block_on(tuesday_sync::sync_structure(&client, &store))?;
    println!(
        "structure: {:.2}s, {} calls",
        t.elapsed().as_secs_f64(),
        store.calls_today()?.calls - before
    );
    for run in 1..=runs {
        let r = futures::executor::block_on(tuesday_sync::first_sync_board(
            &client,
            &store,
            board,
            |_| {},
        ))?;
        println!(
            "run {run}: {} tasks ready in {:.2}s; + {} subitems, all done in {:.2}s; {} calls, {} removed",
            r.items,
            r.tasks_ready.as_secs_f64(),
            r.subitems,
            r.elapsed.as_secs_f64(),
            r.calls,
            r.removed
        );
    }
    let data = store.load_board(board)?;
    let top = data
        .items
        .iter()
        .filter(|i| i.parent_item_id.is_none())
        .count();
    println!(
        "stored: {} groups, {} tasks, {} subitems, {} cells",
        data.groups.len(),
        top,
        data.items.len() - top,
        data.cells.len()
    );
    println!(
        "calls counted today by this database: {}",
        store.calls_today()?.calls
    );
    Ok(())
}

//! Compare ordering strategies on real title ranks with deterministic sample sets.
use rand::{SeedableRng, rngs::StdRng, seq::index};
use roaring::RoaringBitmap;
use rusqlite::{Connection, OpenFlags};
use std::{hint::black_box, time::Instant};

fn main() -> anyhow::Result<()> {
    let path = std::env::args().nth(1).expect("path to works.sqlite");
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let order: Vec<u32> = db.prepare("SELECT n FROM (SELECT row_number() OVER (ORDER BY [index])-1 n,name FROM maniax) ORDER BY name,n")?
        .query_map([],|row|row.get(0))?.collect::<rusqlite::Result<_>>()?;
    let mut ranks = vec![0; order.len()];
    for (rank, &id) in order.iter().enumerate() {
        ranks[id as usize] = rank;
    }
    let mut rng = StdRng::seed_from_u64(42);
    for divisor in [128, 64, 32, 16, 8, 4, 2, 1] {
        let mut measures = [Vec::new(), Vec::new()];
        for iteration in 0..30 {
            let selected: RoaringBitmap =
                index::sample(&mut rng, order.len(), order.len() / divisor)
                    .iter()
                    .map(|i| i as u32)
                    .collect();
            for choice in [iteration % 2, 1 - iteration % 2] {
                let start = Instant::now();
                let ids: Vec<_> = if choice == 0 {
                    order
                        .iter()
                        .copied()
                        .filter(|id| selected.contains(*id))
                        .collect()
                } else {
                    let mut result: Vec<_> = selected.iter().collect();
                    result.sort_unstable_by_key(|id| ranks[*id as usize]);
                    result
                };
                black_box(ids);
                measures[choice].push(start.elapsed().as_micros());
            }
        }
        for times in &mut measures {
            times.sort_unstable();
        }
        println!(
            "1/{divisor} scan={}us sparse={}us",
            measures[0][15], measures[1][15]
        );
    }
    Ok(())
}

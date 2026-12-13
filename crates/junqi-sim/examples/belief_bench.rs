use junqi_core::{random_layout, Board, RulesConfig};
use junqi_info::belief::{BeliefSampler, UniformModel};
use junqi_sim::GameState;
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    if !args.iter().any(|a| a == "--allow-synthetic")
        || !args.iter().any(|a| a == "--assume-provisional")
    {
        return Err("requires --allow-synthetic --assume-provisional".into());
    }
    let rules = RulesConfig::provisional_v1();
    eprintln!("{}", serde_json::to_string(&rules.assumptions())?);
    let board = Board::from_json(include_str!(
        "../../../tests/fixtures/synthetic_play_v2.json"
    ))?;
    let mut game = GameState::new(board, rules.clone(), true)?;
    let mut rng = ChaCha8Rng::seed_from_u64(20261107);
    for seat in 0..4 {
        game.setup(seat, random_layout(&mut rng))?;
    }
    let opening = game.clone();
    let mut mid = game.clone();
    for ply in 1..=7000 {
        if game.is_over() {
            break;
        }
        let moves = game.legal_moves()?;
        let m = moves[rng.gen_range(0..moves.len())];
        game.apply_move(m.from, m.to)?;
        if ply <= 20 {
            mid = game.clone();
        }
    }
    let mut results = Vec::new();
    for (label, state) in [("opening", opening), ("midgame", mid), ("endgame", game)] {
        let info = state.project(0, &rules)?;
        let sampler = BeliefSampler::new(&info, &rules)?;
        let start = std::time::Instant::now();
        let mut checksum = 0_u64;
        const N: u32 = 1000;
        for _ in 0..N {
            let d = sampler.sample(&mut rng, &UniformModel)?;
            checksum = checksum.wrapping_add(d.assignment[0].1 as u64);
            std::hint::black_box(d);
        }
        let seconds = start.elapsed().as_secs_f64();
        results.push(serde_json::json!({"phase":label,"plies":state.ply(),"alive":state.tokens().iter().filter(|t|!t.captured).count(),"samples":N,"seconds":seconds,"worlds_per_second":N as f64/seconds,"checksum":checksum}));
    }
    println!(
        "{}",
        serde_json::to_string_pretty(
            &serde_json::json!({"seed":20261107,"synthetic":true,"benchmarks":results})
        )?
    );
    Ok(())
}

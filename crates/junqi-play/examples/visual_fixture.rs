//! Deterministic legal 100-piece test fixture, not a reconstruction of QQ identities.
use junqi_core::{random_layout, Board, RulesConfig};
use junqi_play::VisualLayout;
use junqi_sim::{PlacedPiece, PlaySession};
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let source = Board::load("data/board.json")?;
    let layout = VisualLayout::from_json(&std::fs::read_to_string("data/board-layout.json")?)?;
    let mut rng = ChaCha8Rng::seed_from_u64(20261108);
    let mut pieces = Vec::new();
    for seat in 0..4 {
        let opening = random_layout(&mut rng);
        opening.validate()?;
        for n in source.nodes.iter().filter(|n| n.seat == Some(seat)) {
            if let Some(piece) = opening.cells[n.layout_slot.ok_or("missing slot")? as usize] {
                pieces.push(PlacedPiece {
                    node: n.id,
                    seat,
                    piece,
                });
            }
        }
    }
    let session = PlaySession::with_policy(
        source.clone(),
        layout.runtime_board(&source)?,
        RulesConfig::provisional_v1(),
        pieces,
        layout.landing_nodes(),
        "vplay-0.1.1-129-v1".into(),
    )?;
    println!("{}", session.save_json()?);
    Ok(())
}

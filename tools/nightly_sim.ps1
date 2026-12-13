param([ulong]$Seed=20261107,[string]$Output='nightly-summary.json')
$ErrorActionPreference='Stop'
cargo run --release --locked -p junqi-cli -- simulate --games 100000 --seed $Seed --allow-synthetic --assume-provisional | Set-Content -LiteralPath $Output -Encoding utf8
exit $LASTEXITCODE

#!/usr/bin/env bash
# Brutal Engine launcher for Linux and macOS.
#   ./run.sh              -> Brutal Editor (build + launch)
#   ./run.sh examples     -> menu of example games
#   ./run.sh sprites_2d   -> run that example directly
#   ./run.sh test         -> run the engine tests
set -e
cd "$(dirname "$0")"

if ! command -v cargo >/dev/null 2>&1; then
  [ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
fi
if ! command -v cargo >/dev/null 2>&1; then
  echo "Rust не найден, устанавливаю (rustup)..."
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
  . "$HOME/.cargo/env"
fi

# name:features:description
EXAMPLES=(
  "sprites_2d::2D: собирай монеты (WASD/стрелки)"
  "menu_game::Игра «Звёздопад» с меню"
  "physics_2d::2D-физика (клик создаёт фигуры)"
  "cubes_3d::3D-сцена с тенями (WASD, Q/E, ПКМ)"
  "physics_3d:physics3d:3D-физика (пробел сбрасывает фигуры)"
  "sprites_2d:audio:2D со звуком"
)

run_example() {
  local name=$1 features=$2
  if [ -n "$features" ]; then
    cargo run --release --features "$features" --example "$name"
  else
    cargo run --release --example "$name"
  fi
}

case "${1:-}" in
  test) exec cargo test ;;
  examples) ;;
  "") cargo build --release -p brutal_editor && exec ./target/release/editor ;;
  *) run_example "$1" "${2:-}"; exit 0 ;;
esac

echo "Brutal Engine. Выбери пример (первая сборка займёт несколько минут):"
i=1
for e in "${EXAMPLES[@]}"; do
  IFS=: read -r name feat desc <<<"$e"
  printf "  %d) %s\n" "$i" "$desc"; i=$((i+1))
done
printf "  t) Тесты движка\n  q) Выход\n> "
read -r choice
case "$choice" in
  q|Q|"") exit 0 ;;
  t|T) exec cargo test ;;
  *)
    e="${EXAMPLES[$((choice-1))]}"
    IFS=: read -r name feat desc <<<"$e"
    run_example "$name" "$feat" ;;
esac

# Brutal Engine

Компактный 2D + 3D игровой движок на Rust: `wgpu` (Vulkan / Metal / DX12 / GL), `winit`, ECS `hecs`, математика `glam`.

## Редактор: открыл, собрал игру мышью, нажал «Экспорт»
Brutal Editor (папка `editor/`) работает как Unity или Godot, только проще: запускаешь программу, расставляешь объекты на сцене, пишешь скрипты, жмёшь «Играть» для проверки и «Экспорт игры», чтобы получить готовую программу.

- Панели: объекты сцены, свойства (позиция, поворот, масштаб, спрайт, текст, камера, физика, скрипт), консоль, ресурсы, редактор скриптов.
- Сцена: ЛКМ выбирает и двигает объект, колесо мыши масштабирует, ПКМ или средняя кнопка сдвигают вид. `Delete` удаляет, `Ctrl+D` дублирует, `Ctrl+S` сохраняет.
- Картинки: перетащите png или jpg в окно редактора, они попадут в `assets/`.
- Скрипты на Rhai без компиляции, список функций в [docs/SCRIPTING.md](docs/SCRIPTING.md). Можно писать и на **Rust, Python, JavaScript** или любом другом установленном языке: [docs/LANGUAGES.md](docs/LANGUAGES.md).
- Отмена и повтор действий: `Ctrl+Z`, `Ctrl+Y` (или `Ctrl+Shift+Z`).
- «Играть» запускает игру прямо в окне редактора (физика, скрипты, ввод), «Стоп» возвращает сцену как была.
- «Экспорт игры» кладёт в `<проект>/export/<название>/` программу и папку `game/`. Эту папку целиком можно отдавать другим.
- Проекты хранятся в `~/BrutalProjects/<название>/` (`project.json`, `scenes/`, `assets/`, `scripts/`). При первом запуске создаётся игра-пример.

Установщик для Windows (без Rust и докачек): см. docs/INSTALLER.md. Запуск: `run.bat` (Windows) или `./run.sh` (Linux/macOS), примеры игр теперь в `run.sh examples`.

**3D в редакторе:** при создании сцены поставьте галочку «3D» — кубы, сферы, плоскости, свет, камера, физика; ЛКМ выбор и перемещение, ПКМ вращение камеры, колесо масштаб; клавиши W/E/R — двигать/вращать/менять размер объекта, F — камера к объекту. Скрипты в 3D — только Rhai. **Rust-проект:** меню «Файл → Rust-проект» создаёт, запускает и собирает игру целиком на Rust из `templates/game`.

**Анимация и тайлкарты:** у спрайта есть «Анимация (лист кадров)» (скрипты: `play_anim`), у объекта — «Тайлкарта» с палитрой, кистью и физическими стенами.

**Клавиши редактора:** Ctrl+S сохранить, Ctrl+Z / Ctrl+Y отмена и повтор, F5 играть, Shift+F5 стоп, Delete удалить, Ctrl+D дублировать.

**Звук:** `play_sound`, `play_music`, `stop_music` в Rhai (подробности в docs/SCRIPTING.md).

**Ограничения редактора:** «Экспорт игры» даёт программу для того ПК, на котором собран редактор (Windows, Linux или macOS). Для телефона: «Файл → Экспорт под Android (.apk)» (нужны Android SDK/NDK и cargo-apk, см. docs/ANDROID.md; не проверено на реальном телефоне).

## Что есть в движке
- Игровой цикл: `update` каждый кадр и `fixed_update` с фиксированным шагом (60 Гц по умолчанию).
- ECS: сущности и компоненты (`engine.world`, это `hecs::World`).
- 2D: батчевые спрайты (инстансинг), спрайт-листы, отражение, поворот, слои по Z, `Camera2D` с зумом, альфа-смешивание.
- 3D: инстансные меши, глубина, направленный свет + Blinn-Phong, тени от направленного света (карта 2048, мягкое сглаживание; `renderer.shadows`, `renderer.shadow_extent`), `Camera3D`, встроенные куб, плоскость, сфера, свои меши через `MeshData`.
- Ввод: клавиатура, мышь, колесо, мультитач. `input.pointer()` одинаково работает с мышью и пальцем.
- 3D-модели: `engine.spawn_model(include_bytes!("model.glb"), Transform::IDENTITY)` (glTF/GLB: меши, цвет материала, текстура цвета; без скелетов и анимаций).
- Звук (функция `audio`): эффекты и музыка WAV/OGG/MP3/FLAC через `engine.audio`.
- UI: экранные кнопки (`ui::spawn_button`, компонент `Button`, `ScreenSpace` для спрайтов в пикселях окна), клики мышью и касанием в `engine.ui_clicks`.
- Сохранения: `Storage` (JSON, любые serde-типы), каталог данных пользователя выбирается по ОС, на Android это приватная папка приложения.
- Тайлкарты: `Tilemap` (из текстовых строк, спрайты тайлов, коллайдеры твёрдых тайлов со слиянием в ряд, запрос «твёрдый ли тайл в точке»).
- Частицы: `ParticleEmitter` (непрерывные или взрыв, цвет, размер и гравитация по времени жизни), частицы это обычные спрайты.
- Твины и easing: `Tween`, `Ease` (QuadOut, BackOut, BounceOut и др.). Случайные числа: `Rng` (повторяемый по seed).
- Иерархия: компонент `Parent`, дочерние трансформы локальны, `despawn_recursive`.
- Анимация спрайтов: `SpriteAnimation` по спрайт-листу (цикл или один раз).
- Физика 2D (rapier2d, функция `physics`, включена по умолчанию): `Body2D` (динамические, статические, кинематические тела; прямоугольники и круги), гравитация, отскок, трение, скорость и импульсы, события столкновений `engine.physics.collisions`.
- Физика 3D (rapier3d, функция `physics3d`): `Body3D` (шар, параллелепипед, капсула), гравитация, отскок, трение, скорость, импульсы, столкновения, поворот записывается в `Transform`.
- Простая физика без rapier: `Velocity2D`, `Collider2D`, поиск пересечений (sort-and-sweep). Для полноценной физики подключайте `rapier`.
- Текст: `Text` в мире или HUD в пикселях окна. TTF-шрифты с кириллицей (`renderer.load_font`) или встроенный пиксельный шрифт (только ASCII).
- Текстуры из PNG/JPEG (`load_texture_bytes`, `load_texture_file`) или из пикселей.

## Запуск без возни
- **Windows:** дважды щёлкни `run.bat`. Если Rust не установлен, скрипт скачает и поставит его сам, потом покажет меню примеров.
- **Linux / macOS:** `./run.sh` (меню) или `./run.sh sprites_2d` (сразу пример). Rust тоже ставится автоматически.
- **Вообще без установки Rust:** залей папку в репозиторий на GitHub. Сценарий `.github/workflows/build.yml` сам соберёт готовые программы для Windows, Linux и macOS и выложит их во вкладке Actions (при теге `v0.1.0` ещё и в Releases). Скачал, распаковал, запустил.

## Быстрый старт
```rust
use brutal_engine::prelude::*;

struct MyGame;
impl Game for MyGame {
    fn init(&mut self, e: &mut Engine) {
        let white = e.renderer.white;
        e.world.spawn((Transform::IDENTITY, Camera2D::default()));
        e.world.spawn((Transform::from_xy(0.0, 0.0),
            Sprite::solid(white, Vec2::splat(64.0), Vec4::new(1.0, 0.4, 0.2, 1.0))));
    }
    fn update(&mut self, e: &mut Engine) {
        if e.input.key_pressed(KeyCode::Escape) { e.quit(); }
    }
}
fn main() { run(AppConfig::default(), MyGame).unwrap(); }
```

```
cargo run --release --example sprites_2d
cargo run --release --example cubes_3d
cargo run --release --example physics_2d
cargo run --release --features physics3d --example physics_3d
cargo run --release --example menu_game   # меню, кнопки, рекорд, кириллица
cargo test
cargo run --release --features audio --example sprites_2d   # со звуком
```

Звук включается флагом `--features audio` и собирается на Linux только с `libasound2-dev`.

## Своя игра и Android
Готовый шаблон лежит в `templates/game`: общий код игры в `src/lib.rs`, запуск на ПК через `src/main.rs`, точка входа для Android `android_main` там же.

```
cd templates/game
cargo run --release --bin my_game_desktop     # ПК
cargo install cargo-apk
cargo apk build --release                      # APK, нужны Android SDK/NDK и цель aarch64-linux-android
```
Без установки NDK APK можно собрать в облаке: скопируйте `.github/workflows/android.yml` в репозиторий своей игры, и GitHub Actions выложит готовый `.apk`.
Ассеты на Android вшивайте через `include_bytes!`.

**Статус:** шаблон проверен на ПК (сборка и запуск). Сборка под Android написана по документации winit 0.30 и cargo-apk, но ни разу не выполнялась.

## Структура
| Файл | Назначение |
|---|---|
| `src/app.rs` | окно, цикл событий, жизненный цикл Android |
| `src/engine.rs` | `Engine`, трейт `Game`, `AppConfig` |
| `src/renderer.rs` | wgpu: 2D и 3D проходы, ассеты |
| `src/components.rs` | Transform, Sprite, MeshRenderer, камеры, свет |
| `src/input.rs`, `time.rs`, `mesh.rs`, `physics.rs`, `physics2d.rs` | ввод, время, геометрия, физика (rapier и простая) |
| `src/ui.rs`, `storage.rs` | кнопки и сохранения |
| `src/tilemap.rs`, `particles.rs`, `tween.rs`, `random.rs` | уровни из тайлов, частицы, твины, случайные числа |
| `src/text.rs`, `font.rs`, `hierarchy.rs`, `animation.rs` | текст, TTF-шрифты, родитель/потомки, анимация спрайтов |
| `src/scene.rs`, `runtime.rs`, `script.rs`, `extscript.rs` | файлы сцен, запуск проекта, скрипты Rhai и внешние языки (функция `scripting`) |
| `editor/` | Brutal Editor (`editor`, на egui) и проигрыватель игр (`player`) |

## Дальше
Скелетная анимация glTF, PBR-материалы, WASM-сборка, экспорт на Android прямо из редактора.

## Лицензии
Движок: MIT. Шрифт Fira Sans в `examples/assets` распространяется по SIL OFL (см. `FiraSans-OFL.txt`).

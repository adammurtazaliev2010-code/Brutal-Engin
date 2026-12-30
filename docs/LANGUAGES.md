# Скрипты на других языках

Кроме встроенного Rhai, скрипты можно писать на любом языке, который **установлен на компьютере**.
Из коробки готовы Python (`.py`), JavaScript на Node.js (`.js`) и Rust (`.rs`). Остальные языки (Ruby, Lua, PHP, Go, что угодно)
подключаются одной строчкой в `languages.json`.

Что нужно сделать:
1. Установить язык (например, Python с python.org или Node.js с nodejs.org) и убедиться, что он запускается из командной строки.
2. В редакторе: «Файл → Языки программирования...» покажет, что найдено.
3. Выбрать язык рядом с кнопкой «Новый скрипт» в свойствах объекта.

**Важно для готовой игры:** скрипты на Python и JS работают, только если этот язык установлен у игрока.
Rhai и Rust работают без установки (Rust-скрипты экспортируются уже скомпилированными). Редактор предупредит об этом при экспорте.

## Python
```python
def start(e):
    pass                      # один раз при старте

def update(e, dt):
    d = 0
    if key_down("Left"):  d -= 1
    if key_down("Right"): d += 1
    set_velocity(e, d * 250, vy(e))
    if key_pressed("Space"):
        impulse(e, 0, 9000)
    print("x =", x(e))        # print идёт в консоль редактора
```

## JavaScript
```javascript
function update(e, dt) {
  move_by(e, 100 * dt, 0);
  if (key_pressed("Space")) set_text(find("Счёт"), "Прыжок!");
}
```

## Rust
Скрипт на Rust компилируется в отдельную программу (нужен только `rustc`, то есть установленный Rust с rustup.rs).
Компиляция идёт при нажатии «Играть» и «Экспорт игры» (первый раз 1-3 секунды, потом берётся готовая сборка,
пока файл не изменился). Ошибки компилятора показываются в консоли редактора.

```rust
fn start(e: u64) {
    set_pos(e, 0.0, 100.0);
}

fn update(e: u64, dt: f32) {
    let dir = (key_down("Right") as i32 - key_down("Left") as i32) as f32;
    set_velocity(e, dir * 250.0, vy(e));
    if key_pressed("Space") {
        impulse(e, 0.0, 9000.0);
    }
    if let Some(score) = find("Счёт") {
        set_text(score, &format!("x = {:.0}", x(e)));
    }
    println!("кадр"); // попадёт в консоль редактора
}
```
Числа в Rust-скриптах `f32`, номера объектов `u64`, `find` возвращает `Option<u64>`. Используется только стандартная
библиотека, сторонние крейты (`cargo add`) в таких скриптах не поддерживаются.
Паника в скрипте не роняет игру: объект просто отключается, а сообщение попадает в консоль.

**Готовая игра не требует Rust у игрока:** собранные программы лежат в `game/scripts/_build` и экспортируются вместе с игрой.
(Собранные программы подходят только для той операционной системы, на которой собраны.)

## Функции (одинаковые во всех языках, как в Rhai)
`dt()`, `time()`, `screen_w()`, `screen_h()`, `key_down(имя)`, `key_pressed(имя)`, `pointer_x()`, `pointer_y()`,
`pointer_down()`, `pointer_pressed()`, `find(имя)`, `exists(e)`, `x(e)`, `y(e)`, `angle(e)`, `vx(e)`, `vy(e)`,
`overlaps(a, b)`, `set_pos`, `move_by`, `set_angle`, `set_scale`, `set_color`, `set_text`, `despawn`,
`set_velocity`, `impulse`, `change_scene`, `quit_game()` (в Python ещё `quit()`), `spawn_sprite`, `spawn_text`.

Отличия от Rhai:
- `spawn_sprite` и `spawn_text` ничего не возвращают: новый объект появится со следующего кадра.
- `set_var`/`get_var`/`global` не нужны: храните состояние в обычных переменных языка.
- Изменения применяются в конце кадра, но `x(e)` после `set_pos` в том же кадре уже видит новое значение.
- Если в `update` случилась ошибка, она появится в консоли, а этот объект перестанет выполнять скрипт.

## Добавить свой язык
Создайте в папке проекта файл `languages.json`:
```json
[
  { "name": "Ruby", "ext": "rb",  "command": "ruby", "args": ["{sdk}/brutal.rb", "{script}"] },
  { "name": "Lua",  "ext": "lua", "command": "lua",  "args": ["{script}"] }
]
```
`{script}` заменяется на путь к скрипту, `{sdk}` на папку `scripts/_sdk` (там лежат `brutal.py` и `brutal.js`, они
пересоздаются автоматически, не правьте их).

Для нового языка нужен небольшой «мост»: программа читает JSON-строки со stdin и пишет ответы в stdout.
Ниже протокол. Пример на Ruby (рабочий, проверен тестом):
```ruby
require 'json'
$stdout.sync = true
STDIN.each_line do |line|
  req = JSON.parse(line)
  cmds = req['run'].map { |e| { op: 'set_pos', e: e, x: 42, y: 7 } }
  puts JSON.generate({ cmds: cmds })
end
```

### Протокол
Один скрипт-файл = один процесс. Каждый кадр движок пишет **одну строку JSON** и ждёт **одну строку** в ответ
(до 2 секунд; первый кадр до 10). `print` и ошибки пишите в **stderr**: они попадут в консоль редактора.
stdout используйте только для ответов.

Запрос:
```json
{ "dt": 0.016, "time": 3.2, "screen": [1280, 720],
  "pointer": { "x": 10, "y": 20, "down": false, "pressed": false },
  "keys_down": ["left"], "keys_pressed": ["space"],
  "entities": [ { "id": 4294967297, "name": "Игрок", "x": 0, "y": 0, "angle": 0, "w": 48, "h": 64, "vx": 0, "vy": 0 } ],
  "run": [4294967297],   // объекты с этим скриптом: вызвать update
  "new": [4294967297] }  // из них те, что появились только что: вызвать start
```
Ответ:
```json
{ "cmds": [ { "op": "set_pos", "e": 4294967297, "x": 5, "y": 0 } ],
  "errors": [ { "e": 4294967297, "msg": "текст ошибки" } ] }
```
Команды (`op`): `set_pos` (`x`,`y`), `move_by` (`x`,`y`), `set_angle` (`a`, градусы), `set_scale` (`x`,`y`),
`set_color` (`c`: [r,g,b,a] от 0 до 1), `set_text` (`text`), `despawn`, `set_velocity` (`x`,`y`), `impulse` (`x`,`y`),
`spawn_sprite` (`x`,`y`,`w`,`h`,`c`), `spawn_text` (`x`,`y`,`text`,`size`), `change_scene` (`name`), `quit`.
У команд над объектом есть поле `e` (id из запроса). Имена клавиш в нижнем регистре: `a`..`z`, `0`..`9`, `left`, `right`,
`up`, `down`, `space`, `enter`, `escape`, `shift`, `ctrl`, `tab`.

## Ограничение
Внешние языки (Python, JS, Rust, свои) работают только с 2D-объектами; 3D-сцены скриптуются на Rhai.

# Задача 2026-12-17: подсказка Soon, поле ввода, разделитель рейла

Три небольшие правки в ОДНОМ файле: `crates/matrix-ui/src/home_screen.rs`.
Другие файлы не менять (в т.ч. `widgets.rs`, `theme.rs`, `login_screen.rs`, `design/`).

## Правила (обязательно)

- Читать ТОЛЬКО указанные диапазоны строк `home_screen.rs` (±20 строк для контекста)
  и, если нужно, `design/style.css` строки 165-186 и 700-735. Больше ничего не читать.
- НЕ читать и не искать в `~/.cargo/registry`, не открывать исходники makepad.
- НЕ запускать приложение, НЕ делать скриншотов, НЕ запускать `cargo clean`,
  НЕ создавать файлы `*.bak-*` и любые новые файлы.
- Проверка в конце (только эти команды):
  `nix develop ./nix#makepad --command cargo fmt --all`
  `nix develop ./nix#makepad --command cargo clippy -p matrix-ui --all-targets -- -D warnings`
  `nix develop ./nix#makepad --command cargo test -p matrix-ui --lib`
  Все должны пройти. На этом работа заканчивается.

## 1. Позиция подсказки Soon (строки ~3434-3456 и ~3630-3660)

Сейчас `fn show_soon_tip(&self, cx, rect)` всегда ставит подсказку справа (или слева
у края окна) по вертикальному центру кнопки. У поля ввода она перекрывает поле,
в шапке — соседние иконки.

Сделать:
- Добавить рядом (вне `impl`) `#[derive(Clone, Copy, Debug, PartialEq)] enum TipSide { Beside, Above, Below }`.
- Вынести расчёт позиции в чистую функцию
  `fn soon_tip_pos(rect: Rect, side: TipSide, window_width: f64) -> DVec2`
  (без `Cx`), константы GAP=8, APPROX_WIDTH=44, APPROX_HEIGHT=22 перенести туда.
  - `Beside` — ровно нынешнее поведение (справа, у правого края — слева, по центру по вертикали).
  - `Above` — по центру кнопки по горизонтали, над ней: `y = rect.pos.y - GAP - APPROX_HEIGHT`.
  - `Below` — по центру по горизонтали, под ней: `y = rect.pos.y + rect.size.y + GAP`.
  - Для Above/Below x зажать в `[0, window_width - APPROX_WIDTH]` (и не меньше 0).
- `show_soon_tip` принимает `side: TipSide` и вызывает `soon_tip_pos`.
- В цикле по массиву `inert` (~3630) выбирать сторону по пути:
  `composer.attach_btn` → `Above`; четыре кнопки `room_header.room_actions.*` → `Below`;
  остальные (рейл, пункты настроек) → `Beside`. Самый простой способ — сделать массив
  пар `(&[LiveId], TipSide)`.
- Добавить в `mod tests` тест `soon_tip_sides`: для rect pos (100,500) size (36,36),
  window_width 1000: Above → y = 470, x = 118-22 = 96; Below → y = 544; Beside → x = 144;
  и Above у правого края (rect pos (980,500)) → x = 956.

## 2. Поле ввода сообщения (строки ~1167-1210, `message_input = <MxTextInput>`)

Макет `.composer__box`: высота 48, радиус 10px, рамка 1px цвета `--surface-variant-line`,
шрифт 14px, отступы 13/14. Сейчас высота Fit (на экране ~41), рамки нет.
Правку делать ТОЛЬКО внутри `message_input = <MxTextInput> { ... }` (общий `MxTextInput`
в widgets.rs не трогать — от него зависят поля логина):
- `height: 48.0` вместо `height: Fit`;
- `padding: {left: 14.0, right: 14.0, top: 13.0, bottom: 13.0}` оставить;
- `draw_bg: { border_size: 1.0, border_radius: 5.0 }` (в Makepad border_radius — ПОЛОВИНА
  визуального радиуса, поэтому 10px → 5.0);
- `draw_text: { text_style: { font_size: 10.5 } }` (14px × 0.75).
Цвета рамки (обычный и мятный при фокусе) уже заданы в `MxTextInput`, их не переопределять.
Обновить комментарий над полем одной-двумя строками.

## 3. Разделитель рейла (строки ~588-595, `RailGroupSep`)

Рейл шириной 66 с отступами по 4, разделитель шириной 32 прижат влево.
Отцентровать: `margin: {top: 2.0, bottom: 2.0, left: 13.0}` ((66 − 8 − 32) / 2 = 13).
Добавить к комментарию, откуда 13.

## Отчёт

В конце коротко: какие строки изменены, вывод трёх команд проверки (последние строки).

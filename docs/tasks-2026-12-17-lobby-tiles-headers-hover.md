# Задача 2026-12-17 (2): плитки комнат, аватары DM и пространства, линии шапок, hover участников

Пять правок в ОДНОМ файле: `crates/matrix-ui/src/home_screen.rs`.
Другие файлы не менять (в т.ч. `theme.rs`, `widgets.rs`, `design/`).

## Правила (обязательно)

- Читать ТОЛЬКО указанные диапазоны строк `home_screen.rs` (±20 строк для контекста).
  Из `theme.rs` можно прочитать только строки 225-300 (`avatar_color`, `initials`).
  Больше ничего не читать.
- НЕ читать и не искать в `~/.cargo/registry`, не открывать исходники makepad.
- НЕ запускать приложение, НЕ делать скриншотов, НЕ запускать `cargo clean`,
  НЕ создавать файлы `*.bak-*` и любые новые файлы.
- Цвета — только существующие токены (`COLOR_*`), новых не вводить.
- Ловушки Makepad (их нарушение компилируется, но ломает экран):
  - `border_radius` — ПОЛОВИНА видимого радиуса: квадрат 30 с радиусом 9 → `4.5`;
    круг N×N → `N/4` (30 → `7.5`, 28 → `7.0`). `N/2` даёт ромб.
  - У `Label` и `Icon` нет `visible`. Скрывать только обёрткой-`View`.
  - `RoundedView`, не `View`, если нужен радиус.
  - `View` шлёт hover/клики только если у него задан `cursor`.
- Проверка в конце (только эти команды):
  `nix develop ./nix#makepad --command cargo fmt --all`
  `nix develop ./nix#makepad --command cargo clippy -p matrix-ui --all-targets -- -D warnings`
  `nix develop ./nix#makepad --command cargo test -p matrix-ui --lib`
  Все должны пройти. На этом работа заканчивается.

## 1. Плитка комнаты в строке списка (DSL `RoomRow`, строки ~108-178)

Макет `.room-row`: gap 10, padding 7/10; `.room-avatar` 30×30, радиус 9,
фон `--secondary-container`, иконка 15px цвета `--secondary-on-container`.

- В `RoomRow`: `spacing: 10.0`, `padding: {left: 10.0, right: 10.0, top: 7.0, bottom: 7.0}`.
- `hash_holder` превратить в плитку: `hash_holder = <RoundedView> { width: 30.0, height: 30.0,
  align: {x: 0.5, y: 0.5}, show_bg: true, draw_bg: { border_radius: 4.5, color: (COLOR_SECONDARY_CONTAINER) } ... }`,
  внутри тот же `hash = <Icon>` (15px), цвет иконки `(COLOR_SECONDARY_ON_CONTAINER)`.
  Имя `hash_holder` сохранить (на него ссылается `draw_room_list`). Обновить комментарий.
- `RoomRowHover`/`RoomRowSelected` наследуют — плитку не трогать в них.

## 2. Аватар собеседника в строке DM (DSL `RoomRow` + `draw_room_list` ~2334-2362)

Макет `.dm-row .avatar`: круг 30×30, инициал жирным 12px (→ `font_size: 9.0`),
фон — цвет пользователя, текст `COLOR_BG_CONTAINER`.

- В `RoomRow` рядом с `hash_holder` (перед `name`) добавить
  `dm_avatar = <RoundedView> { visible: false, width: 30.0, height: 30.0, align: {x: 0.5, y: 0.5},
  show_bg: true, draw_bg: { border_radius: 7.5, color: (COLOR_SECONDARY_CONTAINER) },
  dm_initial = <Label> { draw_text: { color: (COLOR_BG_CONTAINER), text_style: <THEME_FONT_BOLD> { font_size: 9.0 } } } }`.
- В `draw_room_list`: на вкладке Direct (`!show_hash`) показать `dm_avatar`
  (`row.view(id!(dm_avatar)).set_visible(cx, !show_hash)`), задать текст
  `crate::theme::initials(&room.display_name)` и цвет
  `apply_over(cx, live!{ draw_bg: { color: (crate::theme::avatar_color(&room.room_id)) } })` —
  ровно как `show_room_avatar` (~2870) делает для шапки DM, чтобы цвета совпадали.
  На других вкладках `dm_avatar` скрыт (set_visible false — обязательно, строки переиспользуются).

## 3. Аватар пространства в шапке лобби (DSL `lobby_header` ~755-780, `sync_lobby_header` ~2952)

Макет `.lobby__header .avatar`: круг 28×28, инициал 12px, перед заголовком, gap 10.

- В `lobby_header` перед `lobby_title` добавить
  `lobby_space_avatar = <RoundedView> { visible: false, width: 28.0, height: 28.0, align: {x: 0.5, y: 0.5},
  show_bg: true, draw_bg: { border_radius: 7.0, color: (COLOR_SECONDARY_CONTAINER) },
  lobby_space_initial = <Label> { draw_text: { color: (COLOR_BG_CONTAINER), text_style: <THEME_FONT_BOLD> { font_size: 9.0 } } } }`;
  `spacing` шапки сделать 10.0.
- В `sync_lobby_header`: виден только при `LobbyTab::Space` с `Some(selected_space)`;
  инициал `initials(&space.display_name)`, цвет `avatar_color(&space.room_id)` — так же,
  как рейл (~2300-2315), чтобы совпадал с кругом пространства в рейле.
  Во всех остальных случаях — `set_visible(cx, false)`.

## 4. Линии под шапками Home и People (DSL ~755-790 и ~1284-1320)

Макет: `.lobby__header` и `.members__header` имеют `border-bottom: 1px solid --bg-container-line`,
продолжая линию под шапкой таймлайна (`room_header_line`, ~1145).

- Сразу после `lobby_header` (как следующий ребёнок `lobby`) добавить
  `lobby_header_line = <View> { width: Fill, height: 1.0, show_bg: true, draw_bg: { color: (COLOR_BG_CONTAINER_LINE) } }`.
- Сразу после `members_header` — такой же `members_header_line`.

## 5. Hover строки участника (DSL `MemberRow` ~400-430, `draw_members` ~2402, `handle_actions` ~3770)

Макет `.member-row:hover`: фон `--bg-container-hover`. Кликов нет — ничего не открывать.

- По образцу комнат (`RoomRow`/`RoomRowHover`, `hovered_room`): `MemberRow` сделать
  `<RoundedView>` с `show_bg: true`, `draw_bg: { color: (COLOR_BG_CONTAINER), border_radius: 0.0 }`
  и `cursor: Default` (именно Default, не Hand — строка не кликабельна, а без cursor
  hover не приходит). Добавить `MemberRowHover = <MemberRow> { draw_bg: { color: (COLOR_BG_CONTAINER_HOVER) } }`,
  в `members_list` шаблон `member_row_hover = <MemberRowHover> {}`.
- Поле `hovered_member: Option<usize>` рядом с `hovered_room` (~1798), сбрасывать в `None`
  в `set_members` (~2730), в `set_members_error` и везде, где сбрасывается `hovered_room` при `reset`.
- В `draw_members` для `MemberEntry::Member` шаблон `member_row_hover` при
  `self.hovered_member == Some(index)`, иначе `member_row`.
- В `handle_actions` ПЕРЕД циклом по `panes.rail.spaces_list` (там `return`) добавить цикл
  `items_with_actions` по `panes.members_drawer.members_list` с `finger_hover_in`/`finger_hover_out`,
  как для комнат (~3813-3820); при изменении — `self.redraw(cx)`.
- Добавить в `mod tests` чистую функцию-проверку не нужно; достаточно, что существующие тесты проходят.

## Что НЕ делать

- Не добавлять hover/панель действий сообщениям таймлайна.
- Не трогать `show_room_avatar`, рейл, композер, подсказки Soon, прокрутку.

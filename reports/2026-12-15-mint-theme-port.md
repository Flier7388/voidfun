# Отчёт: перенос палитры Arctic Mint в приложение

Дата: 2026-12-15.

## Изменённые файлы

- `crates/matrix-ui/src/theme.rs`
- `crates/matrix-ui/src/home_screen.rs`

Другие файлы не изменялись. В каталоге `crates/matrix-ui/src/` присутствуют уже существовавшие `*.bak*` файлы (не открывались и не изменялись).

## Построчные изменения

### `crates/matrix-ui/src/theme.rs`

- Строки 1–3: заголовок обновлён — источник указан как `design/style.css`, блок `html[data-theme="mint"]` (вместо `:root`).
- Строки 22–29 (DSL, базовая поверхность/текст):
  - `COLOR_BG_CONTAINER = #101518` (было `#1A1A1A`)
  - `COLOR_BG_CONTAINER_HOVER = #1B2429` (было `#262626`)
  - `COLOR_BG_CONTAINER_ACTIVE = #243338` (было `#333333`)
  - `COLOR_BG_CONTAINER_LINE = #3A474E` (было `#404040`)
  - `COLOR_ON_CONTAINER = #E8EEF1` (было `#F2F2F2`)
  - `COLOR_ON_CONTAINER_DIM = #9CAEB7` (было `#F2F2F299`)
  - `COLOR_ON_CONTAINER_FAINT = #7E929C` (было `#F2F2F261`)
  - Комментарий над DIM/FAINT заменён: теперь указано, что это непрозрачные сплошные цвета мятной палитры.
- Строки 32–35 (поверхности):
  - `COLOR_SURFACE_CONTAINER = #171D21`
  - `COLOR_SURFACE_CONTAINER_HOVER = #212C32`
  - `COLOR_SURFACE_CONTAINER_ACTIVE = #28343A`
  - `COLOR_SURFACE_CONTAINER_LINE = #414F57`
- Строки 38–39 (вариантные поверхности): `#222D33`, `#4A5A64`.
- Строки 41–43 (primary): `#5DE4C7`, `#183F39`, `#A2F5E3`.
- Строки 45–46 (secondary): `#2A373E`, `#DCE7EC`.
- Строки 48–49 (critical): `#FF858F`, `#49252C`.
- Строка 51 (success): `#94DE89`.
- Строка 53: комментарий к метрикам уточнён (`design/style.css`'s `:root` block), чтобы не утверждать «тот же блок», что и палитра.
- Строки 144–164 (Rust-зеркала, packed `0xRRGGBBAA`):
  - `COLOR_SURFACE_CONTAINER: 0x171D_21FF` (было `0x2626_26FF`)
  - `COLOR_SURFACE_CONTAINER_HOVER: 0x212C_32FF` (было `0x3333_33FF`)
  - `COLOR_ON_CONTAINER: 0xE8EE_F1FF` (было `0xF2F2_F2FF`)
  - `COLOR_ON_CONTAINER_DIM: 0x9CAE_B7FF` (было `0xF2F2_F299`), комментарий про `0.6` alpha удалён.
  - `COLOR_BG_CONTAINER: 0x1015_18FF` (было `0x1A1A_1AFF`)
  - `COLOR_BG_CONTAINER_HOVER: 0x1B24_29FF` (было `0x2626_26FF`)
  - `COLOR_PRIMARY_MAIN: 0x5DE4_C7FF` (было `0xBDB6_ECFF`)
  - `COLOR_TRANSPARENT: 0x0000_0000` не менялся.
- Строки 169–178 (`MX_USER_COLORS`, порядок сохранён):
  - `[0] 0x8BBF_F5FF` (голубой)
  - `[1] 0xD5A1_E8FF` (сиреневый)
  - `[2] 0xE0C8_79FF` (золотой)
  - `[3] 0xEF98_AEFF` (розовый)
  - `[4] 0xE9B1_84FF` (персиковый)
  - `[5] 0x8FD3_A0FF` (зелёный)
  - `[6] 0xAAA5_F0FF` (лавандовый)
  - `[7] 0xBDD9_8BFF` (салатовый)
  - Старые HSL-комментарии заменены на названия оттенков.

Не менялись: имена/порядок токенов, метрики (`RAIL_WIDTH`, `LOBBY_WIDTH`, `MEMBERS_WIDTH`, `HEADER_HEIGHT`, `PANE_SEPARATOR_WIDTH`, `TIMELINE_MIN_WIDTH`, `LOBBY_MIN_WIDTH`, `RAIL_AVATAR_SIZE`, `RAIL_ITEM_SPACING`, `RAIL_SEPARATOR_WIDTH`), `ROOM_ROW_RADIUS` (остаётся `4.0`), `COLOR_SCRIM`, `COLOR_TRANSPARENT`, тесты.

### `crates/matrix-ui/src/home_screen.rs`

- Строки 120–129 (комментарий у `RoomRow.draw_bg`): убрано утверждение, что выбранная строка берёт `--bg-container-active`; теперь указано, что hover = `--bg-container-hover`, selected = `--primary-container` как `.room-row.is-active`.
- Строки 167–176 (`RoomRowSelected`):
  - `draw_bg.color`: `COLOR_BG_CONTAINER_ACTIVE` -> `COLOR_PRIMARY_CONTAINER`
  - `name.draw_text.color`: `COLOR_ON_CONTAINER` -> `COLOR_PRIMARY_ON_CONTAINER`
- `RoomRowHover` (строки 164–166) не менялся (`COLOR_BG_CONTAINER_HOVER`).

## Проверки (все через `nix develop ./nix#makepad --command ...` из `/home/lor1kos/matrix/matrix`)

### `cargo clippy --workspace --all-targets -- -D warnings`

Успешно (exit code 0).

Вывод (конец):

```text
    Checking matrix-client v0.1.0 (/home/lor1kos/matrix/matrix/crates/matrix-client)
    Checking matrix-ui v0.1.0 (/home/lor1kos/matrix/matrix/crates/matrix-ui)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 3.47s
```

### `cargo test --workspace`

Успешно (exit code 0). Тесты не менялись.

Ключевые результаты:

```text
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out (feedback-dto)
test result: ok. 19 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out (matrix-client)
test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out (matrix-core)
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out (matrix-storage)
test result: ok. 18 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out (matrix-ui lib)
...
test theme::tests::hash_matches_the_javascript_original ... ok
test theme::tests::initials_skip_a_leading_matrix_sigil ... ok
test theme::tests::initials_handle_empty_and_non_ascii_names ... ok
test theme::tests::same_user_always_gets_the_same_color ... ok
test theme::tests::sender_name_prefers_display_name_and_falls_back_to_localpart ... ok
...
test result: ok. 18 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out (matrix-ui bin)
Doc-tests: 0 passed; 0 failed (все crates)
```

### `cargo build`

Успешно (exit code 0).

Вывод (конец):

```text
   Compiling matrix-sdk v0.19.1
   Compiling matrix-sdk-ui v0.19.1
   Compiling matrix-client v0.1.0 (/home/lor1kos/matrix/matrix/crates/matrix-client)
   Compiling matrix-ui v0.1.0 (/home/lor1kos/matrix/matrix/crates/matrix-ui)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 1m 24s
```

## Дополнительные проверки по критериям приёмки

- Поиск старых hex-значений из ТЗ по `theme.rs` (`#1A1A1A`, `#262626`, `#333333`, `#404040`, `#F2F2F2`, `#BDB6EC`, `#413C65`, `#E3E1F7`, `#E69D9D`, `#602929`, `#85E0BA`, `#4D4D4D`, `#595959`) — совпадений нет.
- Поиск старых Rust-констант (`0x2626_26FF`, `0x3333_33FF`, `0xF2F2_F2FF`, `0xF2F2_F299`, `0x1A1A_1AFF`, `0xBDB6_ECFF`) — совпадений нет.
- Поиск старых hex-значений из ТЗ по `home_screen.rs` — совпадений нет.
- `ROOM_ROW_RADIUS` = `4.0` (строка 94 в `theme.rs`) подтверждён.
- Метрики из раздела «Границы» в DSL/Rust-константах не менялись (проверено чтением соответствующих строк).

## Что не проверялось

- Приложение не запускалось, скриншоты не делались (запрещено ТЗ; визуальная проверка — у оркестратора).
- Визуальное соответствие мокапу не проверялось.

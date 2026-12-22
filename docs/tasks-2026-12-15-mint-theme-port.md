# ТЗ: перенос палитры Arctic Mint в приложение

Дата: 2026-12-15. Исполнитель: агент opencode.
Предыстория: палитра выбрана владельцем после сравнения трёх вариантов
на HTML-мокапе (`reports/2026-12-15-palette-prototypes.md`). Значения
ниже уже проверены на контраст; подбирать ничего не нужно.

## Что читать

Только эти файлы:

- `crates/matrix-ui/src/theme.rs` — основная правка.
- `crates/matrix-ui/src/home_screen.rs` — одна правка, задача 3.
- `design/style.css`, блок `html[data-theme="mint"]` — источник значений
  (они продублированы в таблицах ниже; при расхождении верить ТЗ).

**Не исследовать репозиторий.** Не открывать `git/`, `target/`,
`reports/`, `graphify-out/`, `~/.cargo/registry`, файлы `*.bak*`.

## Границы

- Менять **только значения** токенов. Не переименовывать токены, не
  добавлять новые, не удалять существующие, не менять их порядок.
- Не трогать метрики: `RAIL_WIDTH`, `LOBBY_WIDTH`, `MEMBERS_WIDTH`,
  `HEADER_HEIGHT`, `PANE_SEPARATOR_WIDTH`, `TIMELINE_MIN_WIDTH`,
  `LOBBY_MIN_WIDTH`, `RAIL_AVATAR_SIZE`, `RAIL_ITEM_SPACING`,
  `RAIL_SEPARATOR_WIDTH`, и их Rust-зеркала.
- **`ROOM_ROW_RADIUS = 4.0` (строка 96) не трогать.** В Makepad
  `border_radius` даёт вдвое больший визуальный радиус, так что 4.0 —
  это и есть мокапные 8px. Изменение на 8.0 даст 16px.
- Не трогать `COLOR_SCRIM` и `COLOR_TRANSPARENT`.
- Не писать новых тестов, не менять существующие.
- **Не запускать приложение и не делать скриншотов.** Визуальная
  проверка — задача оркестратора. Критерий приёмки заканчивается на
  clippy + tests + build.

## Задача 1. Цвета в `live_design!`

`crates/matrix-ui/src/theme.rs`, блок `live_design!`, строки **21–57**.

| Токен | Было | Стало |
|---|---|---|
| `COLOR_BG_CONTAINER` | `#1A1A1A` | `#101518` |
| `COLOR_BG_CONTAINER_HOVER` | `#262626` | `#1B2429` |
| `COLOR_BG_CONTAINER_ACTIVE` | `#333333` | `#243338` |
| `COLOR_BG_CONTAINER_LINE` | `#404040` | `#3A474E` |
| `COLOR_ON_CONTAINER` | `#F2F2F2` | `#E8EEF1` |
| `COLOR_ON_CONTAINER_DIM` | `#F2F2F299` | `#9CAEB7` |
| `COLOR_ON_CONTAINER_FAINT` | `#F2F2F261` | `#7E929C` |
| `COLOR_SURFACE_CONTAINER` | `#262626` | `#171D21` |
| `COLOR_SURFACE_CONTAINER_HOVER` | `#333333` | `#212C32` |
| `COLOR_SURFACE_CONTAINER_ACTIVE` | `#404040` | `#28343A` |
| `COLOR_SURFACE_CONTAINER_LINE` | `#4D4D4D` | `#414F57` |
| `COLOR_SURFACE_VARIANT_CONTAINER` | `#333333` | `#222D33` |
| `COLOR_SURFACE_VARIANT_LINE` | `#595959` | `#4A5A64` |
| `COLOR_PRIMARY_MAIN` | `#BDB6EC` | `#5DE4C7` |
| `COLOR_PRIMARY_CONTAINER` | `#413C65` | `#183F39` |
| `COLOR_PRIMARY_ON_CONTAINER` | `#E3E1F7` | `#A2F5E3` |
| `COLOR_SECONDARY_CONTAINER` | `#404040` | `#2A373E` |
| `COLOR_SECONDARY_ON_CONTAINER` | `#F2F2F2` | `#DCE7EC` |
| `COLOR_CRITICAL_MAIN` | `#E69D9D` | `#FF858F` |
| `COLOR_CRITICAL_CONTAINER` | `#602929` | `#49252C` |
| `COLOR_SUCCESS_MAIN` | `#85E0BA` | `#94DE89` |

### Важно: два токена теряют альфу

`COLOR_ON_CONTAINER_DIM` и `COLOR_ON_CONTAINER_FAINT` сейчас записаны
как белый с альфой (`#F2F2F299` = 60%, `#F2F2F261` = 38%). Новые
значения — **непрозрачные шестизначные цвета**, подобранные под мятный
фон и проверенные на контраст именно в таком виде.

Писать ровно `#9CAEB7` и `#7E929C`. **Не** дописывать `99`/`61`, не
пересчитывать альфу, не превращать обратно в полупрозрачный белый.
Старые комментарии над этими двумя токенами (про `rgba(242,242,242,0.6)`
и вычисленную альфу) стали неверны — заменить их на пояснение, что
теперь это сплошные цвета из мятной палитры.

## Задача 2. Rust-зеркала

Тот же файл, строки **146–166**. Это ручные дубли DSL-констант для
цветов, выбираемых в рантайме (hover иконок, активная вкладка рельса).
Если их не обновить, рельс и иконки останутся фиолетово-серыми, а
приложение при этом соберётся без единой ошибки.

| Константа | Строка | Было | Стало |
|---|---|---|---|
| `COLOR_SURFACE_CONTAINER` | 146 | `0x2626_26FF` | `0x171D_21FF` |
| `COLOR_SURFACE_CONTAINER_HOVER` | 148 | `0x3333_33FF` | `0x212C_32FF` |
| `COLOR_ON_CONTAINER` | 150 | `0xF2F2_F2FF` | `0xE8EE_F1FF` |
| `COLOR_ON_CONTAINER_DIM` | 152 | `0xF2F2_F299` | `0x9CAE_B7FF` |
| `COLOR_BG_CONTAINER` | 158 | `0x1A1A_1AFF` | `0x1015_18FF` |
| `COLOR_BG_CONTAINER_HOVER` | 160 | `0x2626_26FF` | `0x1B24_29FF` |
| `COLOR_PRIMARY_MAIN` | 162 | `0xBDB6_ECFF` | `0x5DE4_C7FF` |
| `COLOR_TRANSPARENT` | 166 | `0x0000_0000` | не менять |

Обратить внимание на `COLOR_ON_CONTAINER_DIM`: альфа меняется с `99` на
`FF`, потому что цвет стал непрозрачным (см. задачу 1). Сохранить стиль
записи с подчёркиванием (`0x9CAE_B7FF`), как в остальных строках.

Докомментарий у `COLOR_ON_CONTAINER_DIM` говорит «`0x99` is the mockup's
`0.6` alpha» — он станет неверным, переписать.

## Задача 3. Активная строка комнаты получает акцент

`crates/matrix-ui/src/home_screen.rs`, строки **168–177**.

Сейчас:

```rust
RoomRowSelected = <RoomRow> {
    draw_bg: { color: (COLOR_BG_CONTAINER_ACTIVE) }
    name = <Label> {
        width: Fill
        draw_text: {
            color: (COLOR_ON_CONTAINER)
            text_style: { font_size: 11.0 }
        }
    }
}
```

Заменить обе краски на акцентные:

- `draw_bg.color` → `COLOR_PRIMARY_CONTAINER`
- `name.draw_text.color` → `COLOR_PRIMARY_ON_CONTAINER`

`RoomRowHover` (строки 165–167) не трогать — он остаётся на
`COLOR_BG_CONTAINER_HOVER`.

Комментарий в `RoomRow` на строках 121–127 ссылается на
`--bg-container-active` как на источник фона выбранной строки. После
правки это неверно — обновить его: выбранная строка теперь берёт
`--primary-container`, как в `design/style.css` после правки мокапа.

## Задача 4. Цвета аватарок

Тот же `theme.rs`, массив `MX_USER_COLORS` со строки **171**.

Порядок менять нельзя: `color_for_mxid` выбирает по индексу
`hash_code(id) % 8`, и тесты привязаны к индексам, а не к значениям —
поэтому после правки они обязаны проходить без изменений.

| Индекс | Было | Стало |
|---|---|---|
| 0 | `0x80BFFFFF` | `0x8BBF_F5FF` |
| 1 | `0xFF80FFFF` | `0xD5A1_E8FF` |
| 2 | `0x66FFC2FF` | `0xE0C8_79FF` |
| 3 | `0xFF80ADFF` | `0xEF98_AEFF` |
| 4 | `0xFFA366FF` | `0xE9B1_84FF` |
| 5 | `0x33FFF0FF` | `0x8FD3_A0FF` |
| 6 | `0xA3A6FFFF` | `0xAAA5_F0FF` |
| 7 | `0xC2FF80FF` | `0xBDD9_8BFF` |

Построчные комментарии `// hsl(208, 100%, 75%)` и т.д. описывают старые
значения и станут ложью — заменить на названия новых оттенков
(голубой, сиреневый, золотой, розовый, персиковый, зелёный,
лавандовый, салатовый — в этом порядке).

Индекс 2 и индекс 5 поменяли характер намеренно: старые мята и бирюза
сливались с новым мятным акцентом `#5DE4C7`.

## Задача 5. Сверка комментариев

Заголовок `theme.rs` (строки 1–17) говорит, что токены портированы из
`:root` в `design/style.css`. После правки мокапа `:root` — это тема
`cinny`, а приложение берёт `html[data-theme="mint"]`. Обновить
заголовок так, чтобы он называл правильный блок.

Не переписывать документацию целиком — только фактически неверные
утверждения. Комментарии про трапы Makepad, про `hash_code` и про
расхождение Dart-порта не трогать.

## Критерии приёмки

Выполнять в shell `nix develop ./nix#makepad` — иначе линковка
`matrix-ui` падает на отсутствующих X/audio библиотеках, и это не
ошибка кода.

```
nix develop ./nix#makepad --command cargo clippy --workspace --all-targets -- -D warnings
nix develop ./nix#makepad --command cargo test --workspace
nix develop ./nix#makepad --command cargo build
```

1. Clippy чист, предупреждений нет.
2. Тесты проходят, в том числе четыре теста в `theme.rs`. Ни один тест
   не изменён.
3. `cargo build` успешен.
4. Ни одного `#1A1A1A`, `#262626`, `#333333`, `#404040`, `#F2F2F2`,
   `#BDB6EC`, `#413C65`, `#E3E1F7`, `#E69D9D`, `#602929`, `#85E0BA`,
   `#4D4D4D`, `#595959` не осталось в `theme.rs`.
5. Ни одной Rust-константы со старым значением (`0x2626_26FF`,
   `0x3333_33FF`, `0xF2F2_F2FF`, `0xF2F2_F299`, `0x1A1A_1AFF`,
   `0xBDB6_ECFF`) не осталось.
6. `ROOM_ROW_RADIUS` по-прежнему `4.0`; метрики из раздела «Границы»
   не изменились.
7. Изменены ровно два файла: `theme.rs` и `home_screen.rs`.

Запуск приложения в критерии не входит и выполняться не должен.

## Отчёт

`reports/2026-12-15-mint-theme-port.md`: что изменено построчно, вывод
clippy/test/build, и что проверить не удалось с причиной. Не писать
«проверено», если команда не запускалась.

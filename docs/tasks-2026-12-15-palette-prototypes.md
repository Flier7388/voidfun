# ТЗ: два прототипа палитры на HTML-референсе

Дата: 2026-12-15. Исполнитель: агент opencode.
Цель: дать возможность сравнить три визуальных направления прямо в
браузере, **не трогая приложение**.

## Границы задачи

Правится **только** `design/` — это мокап, который приложение не читает.

- `design/style.css` — единственный файл, где меняются значения цветов.
- `design/index.html` — добавляется переключатель тем.
- `design/script.js` — логика переключателя.

**Запрещено трогать:**

- `crates/` — любой Rust. Перенос в `theme.rs` будет отдельной задачей
  после того, как владелец выберет палитру глазами.
- `~/.cargo/registry`, `target/`, `git/`, `nix/`.
- Любые значения в `:root`, кроме перечисленных ниже: `--font`,
  `--rail-w`, `--lobby-w`, `--members-w`, `--header-h` остаются как есть.

Не запускать `cargo build` — задача не содержит Rust.

## Задача 1. Три темы как наборы переменных

`design/style.css`, блок `:root` на строках **2–49**.

Сейчас это один набор из 29 переменных. Нужно превратить в три набора,
переключаемых атрибутом на `<html>`:

- `:root`, `html[data-theme="cinny"]` — **текущие значения без единого
  изменения**. Это база для сравнения, она обязана выглядеть ровно как
  сейчас. Скопировать строки 3–41 дословно, включая `rgba(...)` записи
  `--on-container-dim` / `--on-container-faint` и `hsl(...)` записи
  аватарок — не переводить их в hex.
- `html[data-theme="mint"]` — таблица «Arctic Mint» ниже.
- `html[data-theme="graphite"]` — таблица «Graphite Orange» ниже.

Переменные, не зависящие от темы (`--font`, `--rail-w`, `--lobby-w`,
`--members-w`, `--header-h`, строки 43–48), остаются в `:root` один раз
и в тематические блоки не копируются.

Значения брать **строго из таблиц, посимвольно**. Не округлять, не
подбирать «похожие», не пересчитывать в другой формат. Каждый hex
проверяется автоматически после сдачи.

### Arctic Mint — `data-theme="mint"`

| Переменная | Значение |
|---|---|
| `--bg-container` | `#101518` |
| `--bg-container-hover` | `#1B2429` |
| `--bg-container-active` | `#243338` |
| `--bg-container-line` | `#3A474E` |
| `--on-container` | `#E8EEF1` |
| `--on-container-dim` | `#9CAEB7` |
| `--on-container-faint` | `#7E929C` |
| `--surface-container` | `#171D21` |
| `--surface-container-hover` | `#212C32` |
| `--surface-container-active` | `#28343A` |
| `--surface-container-line` | `#414F57` |
| `--surface-on-container` | `#E8EEF1` |
| `--surface-variant-container` | `#222D33` |
| `--surface-variant-line` | `#4A5A64` |
| `--surface-variant-on-container` | `#E8EEF1` |
| `--primary-main` | `#5DE4C7` |
| `--primary-container` | `#183F39` |
| `--primary-on-container` | `#A2F5E3` |
| `--secondary-container` | `#2A373E` |
| `--secondary-on-container` | `#DCE7EC` |
| `--critical-main` | `#FF858F` |
| `--critical-container` | `#49252C` |
| `--success-main` | `#94DE89` |
| `--mx-uc-1` | `#8BBFF5` |
| `--mx-uc-2` | `#D5A1E8` |
| `--mx-uc-3` | `#E0C879` |
| `--mx-uc-4` | `#EF98AE` |
| `--mx-uc-5` | `#E9B184` |
| `--mx-uc-6` | `#8FD3A0` |
| `--mx-uc-7` | `#AAA5F0` |
| `--mx-uc-8` | `#BDD98B` |

### Graphite Orange — `data-theme="graphite"`

| Переменная | Значение |
|---|---|
| `--bg-container` | `#161616` |
| `--bg-container-hover` | `#232323` |
| `--bg-container-active` | `#292929` |
| `--bg-container-line` | `#434343` |
| `--on-container` | `#EDEAE7` |
| `--on-container-dim` | `#ADA6A0` |
| `--on-container-faint` | `#938A83` |
| `--surface-container` | `#222222` |
| `--surface-container-hover` | `#2E2E2E` |
| `--surface-container-active` | `#343434` |
| `--surface-container-line` | `#4A4A4A` |
| `--surface-on-container` | `#EDEAE7` |
| `--surface-variant-container` | `#2E2E2E` |
| `--surface-variant-line` | `#5E584F` |
| `--surface-variant-on-container` | `#EDEAE7` |
| `--primary-main` | `#FF985C` |
| `--primary-container` | `#5A3018` |
| `--primary-on-container` | `#FFD2B5` |
| `--secondary-container` | `#383838` |
| `--secondary-on-container` | `#E8E4E0` |
| `--critical-main` | `#FF8A8A` |
| `--critical-container` | `#4D2424` |
| `--success-main` | `#8FD98A` |
| `--mx-uc-1` | `#9BBDE8` |
| `--mx-uc-2` | `#D9A6E0` |
| `--mx-uc-3` | `#8ED6AE` |
| `--mx-uc-4` | `#F09BB4` |
| `--mx-uc-5` | `#CFCBA8` |
| `--mx-uc-6` | `#84CBD4` |
| `--mx-uc-7` | `#B0ABEF` |
| `--mx-uc-8` | `#C3D98F` |

## Задача 2. Переключатель тем

`design/index.html` (`<body>` на строке 9, `.app` на строке 76) и
`design/script.js`.

Нужна плавающая панель из трёх кнопок — Cinny / Arctic Mint / Graphite
Orange — которая ставит `data-theme` на `<html>`.

Требования:

- Разметка кладётся **вне** `<div class="app">` (после его закрывающего
  тега), чтобы не попасть внутрь трёхпанельной сетки и не поехать по
  layout'у.
- Позиционирование `position: fixed`, правый нижний угол,
  `z-index` выше всего остального в файле — проверить максимальный
  `z-index` в `style.css` и взять больше.
- Выбор сохраняется в `localStorage` под ключом `mx-theme-preview` и
  восстанавливается при загрузке. Значение по умолчанию при пустом
  хранилище — `cinny`.
- Чтобы при загрузке не мигала чужая тема, `data-theme` выставляется
  инлайновым скриптом в `<head>` до отрисовки, а не в конце `script.js`.
- Активная кнопка визуально отмечена. Стили панели используют те же
  переменные (`--surface-variant-container`, `--on-container` и т. п.),
  чтобы она сама перекрашивалась вместе с темой.
- Никаких внешних файлов, CDN и шрифтов.

## Задача 3. Активная комната получает акцент

`design/style.css`, строка **267**.

Сейчас:

```css
.room-row.is-active { background: var(--bg-container-active); color: var(--on-container); }
```

Заменить на:

```css
.room-row.is-active { background: var(--primary-container); color: var(--primary-on-container); }
```

Строку 266 (`.room-row:hover`) не трогать.

Правка общая для всех трёх тем — она намеренно меняет и базовую
`cinny`, потому что серый фон активной комнаты это недоработка мокапа, а
не его характер. В `cinny` акцентные значения уже есть
(`--primary-container: #413C65`, контраст 7.95 — проверено).

## Задача 4. Ничего не сломалось

- `.room-row` сохраняет `border-radius: 8px` (строка 261). Не менять:
  в `theme.rs` сейчас стоит 4.0, и это расхождение чинится отдельно, в
  задаче по переносу — здесь мокап остаётся эталоном.
- Все 29 переменных должны быть определены в каждой из трёх тем. Ни
  одна не должна «протекать» из `:root` в тему, где её забыли.
- Не добавлять новых переменных сверх перечисленных.

## Критерии приёмки

1. `design/index.html` открывается в браузере, три кнопки переключают
   палитру мгновенно, без перезагрузки.
2. Перезагрузка страницы сохраняет выбранную тему, мигания чужой темы
   при загрузке нет.
3. В теме `cinny` все 29 значений побайтово равны тем, что лежат в
   текущем `:root` (строки 3–41) — включая формат записи `rgba`/`hsl`.
4. В темах `mint` и `graphite` все 29 значений побайтово равны
   таблицам выше.
5. Ширины панелей и высота шапки не изменились ни в одной теме.
6. В `crates/` нет ни одного изменённого файла.
7. Переключатель не перекрывает композер и не влезает в `.app`.

## Отчёт

Записать в `reports/2026-12-15-palette-prototypes.md`: что изменено
построчно, как проверялось, и что из критериев приёмки проверить не
удалось (с причиной). Не писать «проверено», если проверка не
запускалась.

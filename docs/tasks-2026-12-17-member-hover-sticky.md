# Задача 2026-12-17 (3): залипающая подсветка строки участника

Одна правка в ОДНОМ файле: `crates/matrix-ui/src/home_screen.rs`.
Другие файлы не менять.

## Правила (обязательно)

- Читать ТОЛЬКО строки `home_screen.rs`: 425-485 (DSL `MemberRow`/`MemberRowHover`),
  1440-1462 (`members_list`), 1890-1905 (`hovered_member`), 2518-2570 (`draw_members`),
  3930-3960 (цикл hover в `handle_actions`). Больше ничего не читать.
- НЕ читать и не искать в `~/.cargo/registry`, не открывать исходники makepad.
- НЕ запускать приложение, НЕ делать скриншотов, НЕ запускать `cargo clean`,
  НЕ создавать новых файлов.
- Цвета — только существующие токены `COLOR_*`.
- Проверка в конце (только эти команды):
  `nix develop ./nix#makepad --command cargo fmt --all`
  `nix develop ./nix#makepad --command cargo clippy -p matrix-ui --all-targets -- -D warnings`
  `nix develop ./nix#makepad --command cargo test -p matrix-ui --lib`
  Все должны пройти. На этом работа заканчивается.

## Дефект

Если увести курсор со строки участника в пустое место под списком, подсветка
остаётся. Причина (установлена, перепроверять не нужно): при наведении
`draw_members` переключает шаблон строки `member_row` → `member_row_hover`.
`PortalList` при смене шаблона создаёт НОВЫЙ виджет, а Makepad помнит область
наведения старого. Новый виджет не получает HoverIn, поэтому при уходе
курсора не шлёт и HoverOut, и `hovered_member` не сбрасывается.

## Что сделать

Подсвечивать без смены шаблона, чтобы виджет строки оставался прежним:

1. В `draw_members` для `MemberEntry::Member` всегда брать шаблон
   `live_id!(member_row)`. После `list.item(...)` задавать цвет фона строки
   через `apply_over` в ОБОИХ состояниях (иначе переиспользованная строка
   сохранит старый цвет):
   ```rust
   let bg = if self.hovered_member == Some(index) {
       crate::theme::COLOR_BG_CONTAINER_HOVER
   } else {
       crate::theme::COLOR_BG_CONTAINER
   };
   row.apply_over(cx, live! { draw_bg: { color: (Vec4::from_u32(bg)) } });
   ```
   Обе константы — `pub const ...: u32` в `theme.rs` (уже существуют, читать
   `theme.rs` не нужно); `Vec4::from_u32` уже используется в этом файле.
2. Удалить `MemberRowHover` из DSL и `member_row_hover` из `members_list`.
3. Обновить комментарии (в DSL у `MemberRow`, у `hovered_member`, в цикле
   `handle_actions`): подсветка — перекраской фона, не сменой шаблона, и
   одна фраза почему (смена шаблона создаёт новый виджет, и HoverOut теряется).
4. Логику цикла hover в `handle_actions` не менять.
5. Список комнат (`room_list`, `RoomRowHover`) НЕ трогать.

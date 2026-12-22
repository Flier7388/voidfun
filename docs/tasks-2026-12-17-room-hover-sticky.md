# Задача 2026-12-17 (4): залипающая подсветка строки комнаты

Одна правка в ОДНОМ файле: `crates/matrix-ui/src/home_screen.rs`.
Другие файлы не менять. Это повтор уже сделанной правки для списка участников
(см. `draw_members`, строки ~2525-2545 — образец, его НЕ менять).

## Правила (обязательно)

- Читать ТОЛЬКО строки `home_screen.rs`: 195-215 (`RoomRowHover`/`RoomRowSelected`),
  980-992 (`room_list`), 1884-1892 (`hovered_room`), 2425-2470 (`draw_room_list`),
  2525-2545 (образец), 3975-4015 (цикл в `handle_actions`). Больше ничего не читать.
- НЕ читать и не искать в `~/.cargo/registry`, не открывать исходники makepad.
- НЕ запускать приложение, НЕ делать скриншотов, НЕ запускать `cargo clean`,
  НЕ создавать новых файлов.
- Проверка в конце (только эти команды):
  `nix develop ./nix#makepad --command cargo fmt --all`
  `nix develop ./nix#makepad --command cargo clippy -p matrix-ui --all-targets -- -D warnings`
  `nix develop ./nix#makepad --command cargo test -p matrix-ui --lib`
  Все должны пройти. На этом работа заканчивается.

## Дефект (причина установлена, перепроверять не нужно)

`draw_room_list` при наведении меняет шаблон `room_row` → `room_row_hover`.
`PortalList` при смене шаблона создаёт НОВЫЙ виджет; тот не получает HoverIn и
поэтому не шлёт HoverOut, если курсор ушёл из строки без движения внутри неё —
подсветка залипает.

## Что сделать

1. В `draw_room_list` шаблонов остаётся два: `room_row_selected` для выбранной,
   иначе всегда `room_row`. Для НЕвыбранной строки после `list.item(...)`
   задавать фон в ОБОИХ состояниях, как в `draw_members`:
   ```rust
   if !is_selected {
       let bg = if self.hovered_room == Some(index) {
           crate::theme::COLOR_BG_CONTAINER_HOVER
       } else {
           crate::theme::COLOR_BG_CONTAINER
       };
       row.apply_over(cx, live! { draw_bg: { color: (Vec4::from_u32(bg)) } });
   }
   ```
   (Выбранную строку не перекрашивать — её цвет задаёт шаблон `RoomRowSelected`.)
2. Удалить `RoomRowHover` из DSL и `room_row_hover` из `room_list`.
   `RoomRowSelected` и `room_row_selected` оставить.
3. Обновить комментарии у `hovered_room` и в цикле `handle_actions` так же,
   как у участников: перекраска фона, не смена шаблона; почему — одной фразой.
4. Логику цикла в `handle_actions` не менять.

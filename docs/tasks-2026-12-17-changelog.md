# Task: write CHANGELOG.md from the reports

Create one new file, `CHANGELOG.md`, at the repository root, summarising
the project's history from the dated reports in `reports/`.

## Rules — read before anything else

- **Rust не трогать, тестов не писать, cargo не запускать.** This is a
  text-only task. Never run `cargo` of any kind.
- Create exactly one file: `CHANGELOG.md`. Edit nothing else.
- Read only `reports/*.md` (32 files). Do not read images, `reports/assets/`,
  `reports/windows-build-*`, source code, `~/.cargo/registry`, or any
  other directory. Do not run `rg`, `grep` or `find`; the file list is
  below.
- Read each report **once**. Most of them are long; you need the outcome,
  not the reasoning.
- Do not invent anything. Every line must come from a report.

## Format

Language: **Russian**. Format follows *Keep a Changelog*, but grouped by
date because no version has been released yet.

```
# Журнал изменений

Версия 0.1.0-alpha в работе, релизов ещё не было. Подробности каждой записи —
в отчёте из `reports/`, имя которого указано в скобках.

## [Не выпущено] — 0.1.0-alpha

### 2026-12-16
#### Добавлено
- Круглые аватарки отправителей в таймлайне. (`2026-12-16-timeline-avatars-and-density.md`)
#### Изменено
- ...
#### Исправлено
- ...

### 2026-12-15
...
```

- Newest date first. One `###` section per date that has reports.
- Inside a date, only the subsections that have entries, in the order
  Добавлено / Изменено / Исправлено / Удалено.
- One line per user-visible or architectural change, 1–2 short
  sentences, ending with the report filename in backticks and brackets.
  Several reports on one day: each entry names its own report.
- Skip pure process notes (agent runs that produced nothing, budget,
  handoffs) unless they changed the code. `2026-12-10-handoff.md`,
  `2026-12-12-joint-audit-with-codex.md` and
  `2026-12-13-audit-remediation-plan.md` are summaries/plans: use them
  only to cross-check, do not list them as changes.
- Notable migrations get one line each under Изменено: Flutter UI →
  Makepad (2026-12-09/10), palette → Arctic Mint (2026-12-15).
- `2026-12-16-timeline-avatars-and-density.md` has an appendix
  («Дополнение: группировка по времени») — that is a separate entry:
  a pause of more than 30 seconds now starts a new message group.
- Aim for 60–120 lines total.

## Files to read

All `*.md` directly in `reports/`, dated 2026-11-06 through 2026-12-16.

## Acceptance

`CHANGELOG.md` exists, is valid Markdown, every entry cites an existing
report filename. Report back the number of entries per date.

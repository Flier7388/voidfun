# `nix develop ./nix` can't link anything: a space in the repo's own path breaks `NIX_LDFLAGS` (2026-12-03)

## The bug

Inside `nix develop ./nix` (the plain Rust `devShells.default` shell),
`cargo check`/`cargo build` fails to link *any* crate with a native build
script — including crates with no connection to this repo's own code,
e.g. `libc`, `serde`, `proc-macro2`:

```
error: linking with `cc` failed: exit status: 1
  = note: /nix/store/.../binutils-.../bin/ld.bfd: cannot find
    папка/matrix/outputs/out/lib: No such file or directory
```

Not specific to any crate or dependency set — found while sanity-checking
a throwaway `cargo check` crate outside the workspace (a Makepad-based
UI draft depending on `matrix-client` by path, not itself committed
anywhere). A brand-new, minimal crate with nothing but `libc` as a
dependency reproduces it too.

## Root cause

`NIX_LDFLAGS` (set by `devShells.default`'s stdenv setup) contains:

```
-rpath /disk/D/Новая папка/matrix/outputs/out/lib
```

as two whitespace-separated tokens: `-rpath` and the path. The
project's own working-tree path is `/disk/D/Новая папка/matrix` — note
the literal space in `Новая папка`. When the cc-wrapper script that
assembles the final linker command line re-splits `NIX_LDFLAGS` on
whitespace (not shell-quoting-aware), that space inside the path itself
gets treated as a token boundary, same as the space between `-rpath`
and the path was meant to be. The path arrives at `ld` split into two
unrelated-looking fragments — `/disk/D/Новая` (silently swallowed) and
`папка/matrix/outputs/out/lib` (treated as a bare input filename
`ld` can't find) — which is the exact fragment the error message names.

Confirmed directly: `nix develop ./nix -c bash -c 'echo "$NIX_LDFLAGS"'`
prints the single `-rpath .../outputs/out/lib` entry; stripping just
that one substring before invoking `cargo` makes linking succeed again.

This is a property of the repo's *own working-tree path* containing a
space (whatever directory it happens to be checked out under locally),
not of `nix/flake.nix`'s contents — nothing in the flake references the
project path by name; this is nixpkgs' own stdenv/cc-wrapper plumbing
reacting to `$PWD`/`$out` containing a space. Any machine that checks
this repo out under a path with a space will hit the same thing.

## Workaround (not yet a permanent fix)

Strip the broken entry from `NIX_LDFLAGS` before running `cargo` inside
the shell:

```bash
export NIX_LDFLAGS=$(python3 -c '
import os
v = os.environ["NIX_LDFLAGS"]
bad = "-rpath /disk/D/Новая папка/matrix/outputs/out/lib"
print(v.replace(bad, ""))
')
```

(Plain bash `${VAR/pattern/replacement}` also works once the exact
multi-byte substring is right — the first attempt at this during
triage used the wrong flag shape, `-L...` instead of the real
`-rpath PATH` pair, and silently no-opped.)

## Why this wasn't caught before

Every real build so far (`cargo check`/`test` on `matrix-client`,
`flutter build linux`) has apparently run with a checkout path that
happens not to contain a space — this is the first time a build was
run against *this* checkout's actual path. It's worth finding out
whether CI's checkout path has a space too (unlikely, CI runners
generally don't) — if not, this is a local-machine-only trap.

## Suggested permanent fix

Not applied here (out of scope for the task that surfaced this) —
options worth considering later:
- Move the local checkout to a path without a space (the simplest
  real fix, doesn't require touching the flake).
- See if nixpkgs has a tracked issue/fix for `NIX_LDFLAGS` rpath
  entries not surviving a `$PWD`/`$out` with a space, and pin past it.
- A `shellHook` in `nix/flake.nix` that sanitizes `NIX_LDFLAGS` on
  shell entry, as a belt-and-suspenders guard for any future checkout
  path.

# padnav 常用命令入口 —— `just` 列出全部 recipe
# 两个 crate 的版本号各自独立，一次发一个：just release <crate> <level> 升版本号、提交并打 tag（不上传、不推送），然后 just publish <crate>
# cargo publish 一律带 --registry crates-io：本机 cargo 配置把 crates-io 换成了镜像源，不带的话 cargo 拒绝发布

set shell := ["bash", "-cu"]
set positional-arguments

root := justfile_directory()

# 默认：列出所有命令
default:
    @just --list

# ── 测试 ────────────────────────────────────────────────

# 全部单测（两个 crate、全部特性）；just test <cargo test 的其它参数>
test *args:
    cd "{{ root }}" && cargo test --workspace --all-features --locked "$@"

# ── 发布 ────────────────────────────────────────────────

# cargo-release 升一个 crate 的版本号、合成一个提交、打一个 tag（不上传、不推送）：先出计划，答 y 才执行
# just release padnav patch / just release padnav-gpui 0.1.2，之后 just publish <crate>。配置在 release.toml
release crate level:
    #!/usr/bin/env bash
    set -euo pipefail
    cd "{{ root }}"
    cargo release -p "$crate" --no-publish --no-push -x "$level"

# 发布前自查：工作区没有未提交的改动 → 按发布形态 dry-run（不上传）→ 全部特性的测试
publish-check crate:
    #!/usr/bin/env bash
    set -euo pipefail
    cd "{{ root }}"
    if [ -n "$(git status --porcelain)" ]; then
        echo "有未提交的改动，提交后再发布：" >&2
        git status --short >&2
        exit 1
    fi
    cargo publish -p "$crate" --dry-run --registry crates-io
    just test

# 发布一个 crate：just publish padnav / just publish padnav-gpui
publish crate: (publish-check crate)
    cd "{{ root }}" && cargo publish -p "{{ crate }}" --registry crates-io

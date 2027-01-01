# Use bash strict mode
set shell := ["bash", "-eu", "-o", "pipefail", "-c"]

# Read active rust toolchain from mise for display/logging

# Shared env (same as CI)
RUSTFLAGS_BASE := "-Zshare-generics=y -Zthreads=0"
RUSTDOCFLAGS_BASE := "-Zshare-generics=y -Zthreads=0"
WASM_TARGET := "wasm32-unknown-unknown"

# Default: run everything
default:
    @just --list

# Install system libraries used by CI (Ubuntu/Debian)
deps:
	@sudo apt-get update
	@sudo apt-get install --no-install-recommends -y libasound2-dev libudev-dev libwayland-dev

# Format check
fmt:
	@env \
	RUSTFLAGS="{{RUSTFLAGS_BASE}}" \
	RUSTDOCFLAGS="{{RUSTDOCFLAGS_BASE}}" \
	cargo fmt --all -- --check

# Docs check
docs:
	@env \
	RUSTFLAGS="{{RUSTFLAGS_BASE}}" \
	RUSTDOCFLAGS="{{RUSTDOCFLAGS_BASE}}" \
	cargo doc --locked --workspace --profile ci --all-features --document-private-items --no-deps

# Clippy lints
clippy:
	@env \
	RUSTFLAGS="{{RUSTFLAGS_BASE}}" \
	RUSTDOCFLAGS="{{RUSTDOCFLAGS_BASE}}" \
	cargo clippy --locked --workspace --all-targets --profile ci --all-features

# Bevy lints (requires bevy_lint on PATH)
bevy-lints:
	@env \
	RUSTFLAGS="{{RUSTFLAGS_BASE}}" \
	RUSTDOCFLAGS="{{RUSTDOCFLAGS_BASE}}" \
	bevy_lint --locked --workspace --all-targets --profile ci --all-features

# Install Bevy linter via the Bevy CLI installer, then ensure bevy_lint exists
bevy-lint-install:
	@bevy lint install
	@command -v bevy_lint >/dev/null 2>&1 || { echo "bevy_lint not on PATH; ensure installer completed."; exit 1; }

# Tests with cranelift backend
test:
	cargo test --locked --workspace

# Web compilation check with getrandom wasm cfg injection
check-web:
	@env \
	RUSTFLAGS="{{RUSTFLAGS_BASE}} --cfg getrandom_backend=\"wasm_js\"" \
	RUSTDOCFLAGS="{{RUSTDOCFLAGS_BASE}}" \
	cargo check \
	  --config 'profile.web.inherits="dev"' \
	  --profile ci \
	  --lib --examples \
	  --target {{WASM_TARGET}}

# Point wgsl-analyzer at the WESL sources of the bevy version in Cargo.lock.
# The wesl.toml beside the shaders of src/ and of each crate depends on the
# packages this writes to .wesl-deps/; rerun after every bevy bump.
wesl-deps:
	#!/usr/bin/env python3
	import json, pathlib, shutil, subprocess
	out = pathlib.Path(".wesl-deps")
	shutil.rmtree(out, ignore_errors=True)
	meta = json.loads(subprocess.run(
	    ["cargo", "metadata", "--format-version", "1", "--locked"],
	    capture_output=True, check=True).stdout)
	crates = {}
	for package in meta["packages"]:
	    table = (package.get("metadata") or {}).get("wgsl-analyzer")
	    if table and package["name"].startswith("bevy_"):
	        crates[package["name"]] = (pathlib.Path(package["manifest_path"]).parent, table)
	for name, (crate_dir, table) in sorted(crates.items()):
	    shim = out / name
	    shim.mkdir(parents=True)
	    (shim / "src").symlink_to(crate_dir / table.get("root", "shaders"))
	    deps = [d for d in table.get("dependencies", {}) if d in crates or d == "constants"]
	    (shim / "wesl.toml").write_text(
	        f'edition = "{table.get("edition", "2026_pre")}"\nroot = "src"\n\n[dependencies]\n'
	        + "".join(d + ' = { path = "../' + d + '" }\n' for d in deps))
	    print(f"{name} -> {crate_dir}")
	constants = out / "constants" / "shaders"
	constants.mkdir(parents=True)
	(out / "constants" / "wesl.toml").write_text('edition = "2026_pre"\n')
	(constants / "package.wesl").write_text("\n".join(
	    f"const {name}: u32 = {value};" for name, value in [
	        ("MATERIAL_BIND_GROUP", 3),
	        ("CELLS_PER_METER", 10),
	        ("CHUNK_DIM", 1024),
	        ("WORLD_CHUNKS", 16),
	        ("WINDOW_CHUNKS", 5),
	        ("COARSE_FACTOR", 4),
	        ("COARSENING", 1),
	        ("EDGE_FADE_CELLS", 100),
	        ("WORKGROUP_SIZE", 8),
	        ("MAX_DISPLACEMENTS", 64),
	        ("MAX_SOURCES", 64),
	        ("DRY_DEPTH_MM", 10),
	        ("STEPS_PER_SECOND", 60),
	        ("SORTED_FRAGMENT_MAX_COUNT", 128),
	        ("SCREEN_SPACE_SPECULAR_TRANSMISSION_BLUR_TAPS", 128),
	        ("MAX_DIRECTIONAL_LIGHTS", 128),
	        ("MAX_CASCADES_PER_LIGHT", 128),
	        ("WORLD_CACHE_SIZE", 128),
	        ("SHADOW_SAMPLES", 128),
	    ]) + "\n")

# Run everything in CI order
all: fmt docs clippy bevy-lints test check-web

# Clean
clean:
	@cargo clean

# Run the demo example natively via Bevy CLI
run:
	@env \
	RUSTFLAGS="{{RUSTFLAGS_BASE}}" \
	RUSTDOCFLAGS="{{RUSTDOCFLAGS_BASE}}" \
	bevy run --example demo

# Run the demo drawn by the ray-marched renderer natively via Bevy CLI
run-sdf:
	@env \
	RUSTFLAGS="{{RUSTFLAGS_BASE}}" \
	RUSTDOCFLAGS="{{RUSTDOCFLAGS_BASE}}" \
	bevy run --example sdf_demo

# Run the train example natively via Bevy CLI
run-train:
	@env \
	RUSTFLAGS="{{RUSTFLAGS_BASE}}" \
	RUSTDOCFLAGS="{{RUSTDOCFLAGS_BASE}}" \
	bevy run --example train

# Run the demo example on the web via Bevy CLI
# Bevy CLI handles building to wasm32-unknown-unknown and serving locally.
# Panics at startup: a browser has no file system to read assets/terrain from.
run-web:
	@env \
	RUSTFLAGS="{{RUSTFLAGS_BASE}}" \
	RUSTDOCFLAGS="{{RUSTDOCFLAGS_BASE}}" \
	bevy run --example demo web

TERRAIN_DIR := "assets/terrain"
TERRAIN_PIN := "assets/terrain.release"
TERRAIN_REPO := "julianbieber/watery_terrain"
CLOUDS_FILE := "assets/clouds.bin"
CLOUDS_PIN := "assets/clouds.release"

# Generate assets/clouds.bin procedurally (CLOUD_DIM x CLOUD_DIM RG32Float, interleaved base+thickness f32 pairs)
clouds-generate:
	#!/usr/bin/env bash
	set -euo pipefail
	python3 -c "
	import struct, math
	dim = 1024
	with open('{{CLOUDS_FILE}}', 'wb') as f:
	    for z in range(dim):
	        for x in range(dim):
	            u = x / dim
	            v = z / dim
	            base = 110.0 + 12.0 * math.sin(2 * math.pi * u * 5) + 8.0 * math.cos(2 * math.pi * v * 4) + 6.0 * math.sin(2 * math.pi * (u + v) * 8) + 4.0 * math.sin(2 * math.pi * (u - v) * 11)
	            wave = math.sin(2 * math.pi * u * 9) * math.cos(2 * math.pi * v * 7) + 0.5 * math.sin(2 * math.pi * (u + v) * 13)
	            coverage = max(0.0, min(1.0, (wave + 0.6) * 1.5))
	            coverage = coverage * coverage * (3.0 - 2.0 * coverage)
	            thickness = coverage * (5.0 + 3.0 * math.cos(2 * math.pi * u * 6) + 2.0 * math.sin(2 * math.pi * v * 5))
	            f.write(struct.pack('<ff', base, thickness))
	"
	sum=$(sha256sum {{CLOUDS_FILE}} | cut -d' ' -f1)
	echo "wrote {{CLOUDS_FILE}}"
	echo "sha256: $sum"
	echo "tag: clouds-${sum:0:12}"

# Download the terrain export and cloud heightmap their pin files pin; no-op if present, fails on a checksum mismatch
terrain-fetch:
	#!/usr/bin/env bash
	set -euo pipefail
	read -r tag sum < {{TERRAIN_PIN}}
	stamp={{TERRAIN_DIR}}/.release
	if [[ -f $stamp && "$(cat "$stamp")" == "$tag $sum" ]]; then
	    echo "terrain $tag already present"
	else
	    tmp=$(mktemp -d)
	    trap 'rm -rf "$tmp"' EXIT
	    curl -fsSL --retry 3 -o "$tmp/terrain.tar" \
	        "https://github.com/{{TERRAIN_REPO}}/releases/download/$tag/terrain.tar"
	    echo "$sum  $tmp/terrain.tar" | sha256sum -c --quiet
	    rm -f {{TERRAIN_DIR}}/terrain.ron {{TERRAIN_DIR}}/chunk_*
	    tar -xf "$tmp/terrain.tar" -C {{TERRAIN_DIR}}
	    echo "$tag $sum" > "$stamp"
	    echo "terrain $tag fetched"
	fi
	if [[ -f {{CLOUDS_PIN}} ]]; then
	    read -r ctag csum < {{CLOUDS_PIN}}
	    if [[ -f {{CLOUDS_FILE}} && "$(sha256sum {{CLOUDS_FILE}} | cut -d' ' -f1)" == "$csum" ]]; then
	        echo "clouds $ctag already present"
	    else
	        curl -fsSL --retry 3 -o {{CLOUDS_FILE}} \
	            "https://github.com/{{TERRAIN_REPO}}/releases/download/$ctag/clouds.bin"
	        echo "$csum  {{CLOUDS_FILE}}" | sha256sum -c --quiet
	        echo "clouds $ctag fetched"
	    fi
	fi

# Publish assets/terrain and assets/clouds.bin as releases tagged by their checksums and pin them
terrain-publish:
	#!/usr/bin/env bash
	set -euo pipefail
	tmp=$(mktemp -d)
	trap 'rm -rf "$tmp"' EXIT
	(cd {{TERRAIN_DIR}} && tar -cf "$tmp/terrain.tar" --sort=name --owner=0 --group=0 \
	    --numeric-owner --mtime=@0 terrain.ron chunk_*)
	sum=$(sha256sum "$tmp/terrain.tar" | cut -d' ' -f1)
	tag="terrain-${sum:0:12}"
	if gh release view "$tag" --repo {{TERRAIN_REPO}} >/dev/null 2>&1; then
	    echo "release $tag already published"
	else
	    rev=$(rg -o 'watershed" = "rev:([0-9a-f]+)' -r '$1' mise.toml)
	    gh release create "$tag" "$tmp/terrain.tar" --repo {{TERRAIN_REPO}} --latest=false \
	        --title "$tag" --notes "Terrain export for assets/terrain, baked with watershed $rev."
	fi
	echo "$tag $sum" > {{TERRAIN_PIN}}
	echo "$tag $sum" > {{TERRAIN_DIR}}/.release
	echo "pinned $tag"
	if [[ -f {{CLOUDS_FILE}} ]]; then
	    csum=$(sha256sum {{CLOUDS_FILE}} | cut -d' ' -f1)
	    ctag="clouds-${csum:0:12}"
	    if gh release view "$ctag" --repo {{TERRAIN_REPO}} >/dev/null 2>&1; then
	        echo "release $ctag already published"
	    else
	        gh release create "$ctag" {{CLOUDS_FILE}} --repo {{TERRAIN_REPO}} --latest=false \
	            --title "$ctag" --notes "Cloud heightmap for assets/clouds.bin, generated by just clouds-generate."
	    fi
	    echo "$ctag $csum" > {{CLOUDS_PIN}}
	    echo "pinned $ctag"
	fi

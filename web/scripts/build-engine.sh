#!/bin/sh
# Builds the Photo engine (bindings/wasm) to WebAssembly into public/engine, where the
# editor loads it from its own package. Needs wasm-pack.
set -eu
web="$(cd "$(dirname "$0")/.." && pwd)"
repo="$(cd "$web/.." && pwd)"
if toolchain="$(rustc --print sysroot 2>/dev/null)" && [ -d "$toolchain/lib" ]; then
  export DYLD_FALLBACK_LIBRARY_PATH="$toolchain/lib${DYLD_FALLBACK_LIBRARY_PATH:+:$DYLD_FALLBACK_LIBRARY_PATH}"
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$repo/target}"
cd "$repo"
wasm-pack build bindings/wasm --target web --release --no-typescript --out-dir "$web/public/engine"
rm -f "$web/public/engine/.gitignore" "$web/public/engine/package.json"
# The engine's own fonts that the web build does not embed, flat in public/resources/fonts (from the
# kition-fonts checkout next to the repository, or KITION_FONTS_DIR): the engine asks for one once
# type needs it (crates/support/text/src/package.rs, web/src/engine.ts). The last three are families
# of the Type tool's list too, so the manifest below names them.
kition_fonts="${KITION_FONTS_DIR:-$repo/../kition-fonts}"
rm -rf "$web/public/resources/fonts"
# own <folder in kition-fonts> <font file> <its licence there> <the licence's name here>
own() {
  if [ -f "$kition_fonts/$1/$2" ]; then
    mkdir -p "$web/public/resources/fonts"
    cp "$kition_fonts/$1/$2" "$web/public/resources/fonts/"
    cp "$kition_fonts/$1/$3" "$web/public/resources/fonts/$4"
  else
    echo "warning: no $kition_fonts/$1/$2 (kition-fonts checkout); type that needs it will show as boxes" >&2
  fi
}
own fonts/droid-sans-fallback DroidSansFallbackFull.ttf NOTICE DroidSansFallback-NOTICE.txt
own fonts/smiley-sans SmileySans-Oblique.otf OFL.txt SmileySans-OFL.txt
own photo/fonts/noto-sans-sc NotoSansSC-Regular.otf OFL.txt NotoSansSC-OFL.txt
own fonts/nanum-gothic NanumGothic-Regular.ttf OFL.txt NanumGothic-OFL.txt
# The Type tool's other families, loaded when a person picks one or a
# document uses it: each kition-fonts folder is copied whole (the font files with their licence
# beside them), and their lines of kition-fonts' manifest become public/resources/fonts/manifest.txt, which
# the editor reads (web/src/fonts/). Latin sans, serif, mono and display, Chinese Kai and a Mincho
# (Song-style) face, Japanese, Korean and Arabic; NOTICE names them all.
served="arimo carlito bricolage-grotesque lora tinos caladea cousine ma-shan-zheng shippori-mincho biz-udmincho biz-udpgothic noto-sans-arabic"
if [ -f "$kition_fonts/fonts/manifest.txt" ]; then
  mkdir -p "$web/public/resources/fonts"
  {
    echo "# The Type tool's served fonts, from kition-fonts' manifest (written by scripts/build-engine.sh)."
    # The engine's own, by their flat names.
    sed -n -e 's,fonts/smiley-sans/SmileySans,fonts/SmileySans,p' -e 's,fonts/nanum-gothic/NanumGothic,fonts/NanumGothic,p' "$kition_fonts/fonts/manifest.txt" |
      sed -e 's,fonts/smiley-sans/OFL,fonts/SmileySans-OFL,' -e 's,fonts/nanum-gothic/OFL,fonts/NanumGothic-OFL,'
    for family in $served; do
      if [ -d "$kition_fonts/fonts/$family" ]; then
        cp -R "$kition_fonts/fonts/$family" "$web/public/resources/fonts/"
        grep -F " | fonts/$family/" "$kition_fonts/fonts/manifest.txt" || true
      else
        echo "warning: kition-fonts has no fonts/$family; the Type tool's list leaves it out" >&2
      fi
    done
    if [ -f "$kition_fonts/photo/fonts/manifest.txt" ]; then
      sed -n '/ | photo\/fonts\/noto-sans-sc\//{s,photo/fonts/noto-sans-sc/NotoSansSC,fonts/NotoSansSC,;s,photo/fonts/noto-sans-sc/OFL,fonts/NotoSansSC-OFL,;p;}' "$kition_fonts/photo/fonts/manifest.txt"
    fi
  } > "$web/public/resources/fonts/manifest.txt"
fi

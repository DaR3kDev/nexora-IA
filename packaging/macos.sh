#!/bin/sh
# Nexora IA.app dentro de un .dmg. Uso: sh packaging/macos.sh 0.2.0 aarch64
set -eu
version=$1
work=$(mktemp -d)
app="$work/disco/Nexora IA.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$work/nexora.iconset" dist
cp target/release/NexoraIA "$app/Contents/MacOS/"

for size in 16 32 128 256; do
    sips -z $size $size assets/nexora.png --out "$work/nexora.iconset/icon_${size}x$size.png" > /dev/null
done
iconutil -c icns "$work/nexora.iconset" -o "$app/Contents/Resources/nexora.icns"

cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Nexora IA</string>
    <key>CFBundleIdentifier</key><string>io.github.dar3kdev.nexora-ia</string>
    <key>CFBundleExecutable</key><string>NexoraIA</string>
    <key>CFBundleIconFile</key><string>nexora</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF
plutil -lint "$app/Contents/Info.plist"

# Firma local, sin certificado: macOS pide permiso la primera vez que se abre.
codesign --force --deep --sign - "$app"
ln -s /Applications "$work/disco/Aplicaciones"
hdiutil create -volname "Nexora IA" -srcfolder "$work/disco" -format UDZO -ov "dist/NexoraIA-instalador-macos-$2.dmg"
rm -rf "$work"

%global _lto_cflags %{nil}
%global debug_package %{nil}

Name:           smartconnect-linux
Version:        0.3.0
Release:        1%{?dist}
Summary:        Unofficial Linux peer for the Motorola Smart Connect phone app

License:        GPL-3.0-or-later
URL:            https://github.com/Lalitmukesh69/smartconnect-Linux
Source0:        https://github.com/Lalitmukesh69/smartconnect-Linux/archive/refs/tags/v%{version}.tar.gz#/smartconnect-linux-%{version}.tar.gz
Source1:        smartconnect-linux-%{version}-vendor.tar.xz

ExclusiveArch:  x86_64 aarch64

%if 0%{?fedora}
BuildRequires:  cargo >= 1.88
BuildRequires:  rust >= 1.88
BuildRequires:  pkgconf-pkg-config
BuildRequires:  dbus-devel
BuildRequires:  wayland-devel
BuildRequires:  gstreamer1-devel
BuildRequires:  gstreamer1-plugins-base-devel
BuildRequires:  gstreamer1-plugins-bad-free-devel
BuildRequires:  gtk4-devel >= 4.18
BuildRequires:  libadwaita-devel >= 1.7
BuildRequires:  systemd-rpm-macros
BuildRequires:  desktop-file-utils

Requires:       avahi
Requires:       avahi-tools
Requires:       bluez
Requires:       wl-clipboard
Requires:       gstreamer1-plugins-good
Requires:       gstreamer1-plugins-bad-free
Requires:       libnice-gstreamer1
Requires:       gstreamer1-plugin-libav
Requires:       pipewire-gstreamer
Requires:       hicolor-icon-theme
Recommends:     fuse3
Recommends:     NetworkManager
Recommends:     libxkbcommon-utils
%endif

%if 0%{?suse_version}
BuildRequires:  cargo >= 1.88
BuildRequires:  rust >= 1.88
BuildRequires:  pkg-config
BuildRequires:  dbus-1-devel
BuildRequires:  wayland-devel
BuildRequires:  gstreamer-devel
BuildRequires:  gstreamer-plugins-base-devel
BuildRequires:  gstreamer-plugins-bad-devel
BuildRequires:  gtk4-devel >= 4.18
BuildRequires:  libadwaita-devel >= 1.7
BuildRequires:  systemd-rpm-macros
BuildRequires:  desktop-file-utils

Requires:       avahi
Requires:       avahi-utils
Requires:       bluez
Requires:       wl-clipboard
Requires:       gstreamer-plugins-good
Requires:       gstreamer-plugins-bad
Requires:       gstreamer-plugins-nice
Requires:       gstreamer-plugins-libav
Requires:       hicolor-icon-theme
Recommends:     gstreamer-plugin-pipewire
Recommends:     fuse3
Recommends:     NetworkManager
Recommends:     libxkbcommon-tools
%endif

%description
Unofficial Linux companion for the Motorola Smart Connect (Ready For) Android
app over local Wi-Fi and Bluetooth LE. Includes smartconnectd, the GTK4/libadwaita
desktop GUI, screen mirroring and app streaming, wireless second display, Cross
Control, webcam streaming, FUSE phone storage mount, PC folder sharing, and the
Noctalia Shell plugin.

%prep
%setup -q -n smartconnect-Linux-%{version} -a 1

if [ -d vendor ]; then
  mkdir -p .cargo
  cat > .cargo/config.toml << 'EOF'
[source.crates-io]
replace-with = "vendored-sources"

[source.vendored-sources]
directory = "vendor"
EOF
fi

%build
cargo build --release --workspace --frozen

%install
for b in smartconnectd smartconnect-mirror smartconnect-crosscontrol smartconnect-display \
         smartconnect-webcam smartconnect-files smartconnect-fex smartconnect-gui; do
  install -Dm755 "target/release/${b}" "%{buildroot}%{_bindir}/${b}"
done

install -d "%{buildroot}%{_userunitdir}"
sed -e "s|%%h/\.local/bin/|%{_bindir}/|g" \
    -e "s|%%h/\.local/share/doc/smartconnect-linux/|%{_docdir}/%{name}/|g" \
    packaging/systemd/smartconnectd.service > "%{buildroot}%{_userunitdir}/smartconnectd.service"
chmod 644 "%{buildroot}%{_userunitdir}/smartconnectd.service"

install -d "%{buildroot}%{_datadir}/applications"
sed "s|^Exec=smartconnect-gui|Exec=%{_bindir}/smartconnect-gui|" \
    packaging/dev.smartconnect.Linux.desktop > "%{buildroot}%{_datadir}/applications/dev.smartconnect.Linux.desktop"
chmod 644 "%{buildroot}%{_datadir}/applications/dev.smartconnect.Linux.desktop"
sed "s|^Exec=smartconnect-display|Exec=%{_bindir}/smartconnect-display|" \
    packaging/dev.smartconnect.Display.desktop > "%{buildroot}%{_datadir}/applications/dev.smartconnect.Display.desktop"
chmod 644 "%{buildroot}%{_datadir}/applications/dev.smartconnect.Display.desktop"

install -Dm644 packaging/flatpak/dev.smartconnect.Linux.metainfo.xml \
    "%{buildroot}%{_datadir}/metainfo/dev.smartconnect.Linux.metainfo.xml"

install -Dm644 packaging/dev.smartconnect.Linux.svg \
    "%{buildroot}%{_datadir}/icons/hicolor/scalable/apps/dev.smartconnect.Linux.svg"
for s in 16 24 32 48 64 128 256 512; do
  if [ -f "packaging/icons/hicolor/${s}x${s}/apps/dev.smartconnect.Linux.png" ]; then
    install -Dm644 "packaging/icons/hicolor/${s}x${s}/apps/dev.smartconnect.Linux.png" \
        "%{buildroot}%{_datadir}/icons/hicolor/${s}x${s}/apps/dev.smartconnect.Linux.png"
  fi
done

install -Dm644 packaging/README.md "%{buildroot}%{_docdir}/%{name}/README.md"

plugin_dst="%{buildroot}%{_datadir}/smartconnect-linux/noctalia-plugin/smart-connect"
while IFS= read -r -d '' f; do
  install -Dm644 "noctalia-plugin/smart-connect/${f}" "${plugin_dst}/${f}"
done < <(cd noctalia-plugin/smart-connect && find . -type f ! -name settings.json -printf '%%P\0')

%check
desktop-file-validate "%{buildroot}%{_datadir}/applications/dev.smartconnect.Linux.desktop"
desktop-file-validate "%{buildroot}%{_datadir}/applications/dev.smartconnect.Display.desktop"
cargo test --release --workspace --frozen

%post
%if 0%{?systemd_user_post:1}
%systemd_user_post smartconnectd.service
%endif
if [ "$1" = 1 ]; then
  cat <<'EOF'
Smart Connect for Linux, per user:
  systemctl --user enable --now smartconnectd     # start the daemon with your graphical session
  smartconnectd pair                              # show a QR to scan in Smart Connect on the phone

Noctalia Shell plugin (optional; copy so Noctalia can save its settings):
  mkdir -p ~/.config/noctalia/plugins/smart-connect
  cp -r %{_datadir}/smartconnect-linux/noctalia-plugin/smart-connect/. ~/.config/noctalia/plugins/smart-connect/

Firewall (TCP 52020 and mDNS UDP 5353), vkms, and v4l2loopback:
  %{_docdir}/%{name}/README.md
EOF
fi

%preun
%if 0%{?systemd_user_preun:1}
%systemd_user_preun smartconnectd.service
%endif

%files
%license LICENSE
%doc %{_docdir}/%{name}/README.md
%{_bindir}/smartconnectd
%{_bindir}/smartconnect-mirror
%{_bindir}/smartconnect-crosscontrol
%{_bindir}/smartconnect-display
%{_bindir}/smartconnect-webcam
%{_bindir}/smartconnect-files
%{_bindir}/smartconnect-fex
%{_bindir}/smartconnect-gui
%{_userunitdir}/smartconnectd.service
%{_datadir}/applications/dev.smartconnect.Linux.desktop
%{_datadir}/applications/dev.smartconnect.Display.desktop
%{_datadir}/metainfo/dev.smartconnect.Linux.metainfo.xml
%{_datadir}/icons/hicolor/scalable/apps/dev.smartconnect.Linux.svg
%{_datadir}/icons/hicolor/*/apps/dev.smartconnect.Linux.png
%{_datadir}/smartconnect-linux/

%changelog
* Sun Dec 06 2026 Lalit mukesh <lalitmukesh69@users.noreply.github.com> - 0.3.0-1
- Release v0.3.0: Light/Dark theme overhaul, integrated Settings page, ThinLTO/zero-poll performance optimizations, webcam frontend controls, and RPM/Flatpak/Arch packaging

* Sat Dec 05 2026 Lalit mukesh <lalitmukesh69@users.noreply.github.com> - 0.2.0-1
- Initial RPM package and COPR-ready spec for Smart Connect for Linux

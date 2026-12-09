# RPM spec for VYTRON.
#
# Built by scripts/package-rpm.sh, which passes the release binary and asset
# paths in so the build works from a source tree without an installed copy.
#
# VYTRON is a single unprivileged binary: no service, no daemon, no %post
# scriptlets, nothing created outside the user's own home directory at runtime.

Name:           vytron
Version:        0.3.0
Release:        1%{?dist}
Summary:        System intelligence and optimization for older computers

License:        Apache-2.0
URL:            https://github.com/vytron-labs/vytron
Source0:        vytron-binary
Source1:        vytron.desktop
Source2:        vytron-256.png
Source3:        vytron-512.png
Source4:        LICENSE

BuildArch:      x86_64

# Runtime libraries the binary links against (dlopen'd at start-up).
Requires:       libX11
Requires:       libxkbcommon
Requires:       mesa-libGL
Recommends:     libwayland-client

# The .desktop file is validated at build time where desktop-file-utils exists.
%if 0%{?suse_version}
BuildRequires:  desktop-file-utils
%endif

%description
VYTRON detects real hardware, monitors CPU and memory, analyses startup
applications, checks gaming compatibility, benchmarks local workloads and
generates diagnostic reports.

No account, no telemetry and no administrator rights. The only network
feature is the read-only tweak library, which you open yourself.

%prep

%build

%install
rm -rf %{buildroot}
install -d %{buildroot}%{_bindir}
install -d %{buildroot}%{_datadir}/applications
install -d %{buildroot}%{_datadir}/icons/hicolor/256x256/apps
install -d %{buildroot}%{_datadir}/icons/hicolor/512x512/apps
install -d %{buildroot}%{_docdir}/%{name}

install -m 0755 %{vytron_binary} %{buildroot}%{_bindir}/vytron
install -m 0644 %{_sourcedir}/vytron.desktop %{buildroot}%{_datadir}/applications/vytron.desktop
install -m 0644 %{_sourcedir}/vytron-256.png %{buildroot}%{_datadir}/icons/hicolor/256x256/apps/vytron.png
install -m 0644 %{_sourcedir}/vytron-512.png %{buildroot}%{_datadir}/icons/hicolor/512x512/apps/vytron.png
install -m 0644 %{_sourcedir}/LICENSE %{buildroot}%{_docdir}/%{name}/LICENSE

%files
%license %{_docdir}/%{name}/LICENSE
%{_bindir}/vytron
%{_datadir}/applications/vytron.desktop
%{_datadir}/icons/hicolor/256x256/apps/vytron.png
%{_datadir}/icons/hicolor/512x512/apps/vytron.png

%changelog
* Wed Dec 09 2026 VYTRON LABS <maintainers@vytron.invalid> - 0.3.0-1
- Adds the Tweak Library page: browse approved community tweaks inside the app.
* Thu Nov 26 2026 VYTRON LABS <maintainers@vytron.invalid> - 0.2.0-1
- Validation release: Windows DXGI GPU/VRAM and storage-media detection, Epic
  and GOG game discovery, deferred start-up scans, cached device health.
* Sun Nov 22 2026 VYTRON LABS <maintainers@vytron.invalid> - 0.1.0-1
- First release.

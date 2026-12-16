# Copyright 2026 AniTrack contributors
# Distributed under the terms of the GNU General Public License v2

EAPI=8

RUST_MIN_VER="1.89.0"

inherit cargo desktop git-r3 xdg

DESCRIPTION="Desktop AniList tracker with an offline SQLite library"
HOMEPAGE="https://github.com/4ndrs/anitrack"
EGIT_REPO_URI="https://github.com/4ndrs/anitrack.git"

# The application source does not currently declare a redistribution license.
LICENSE="all-rights-reserved"
SLOT="0"
RESTRICT="mirror bindist"

DEPEND="
	dev-db/sqlite:3
	dev-libs/glib:2
	dev-libs/openssl:=
	net-libs/libsoup:3.0
	net-libs/webkit-gtk:4.1
	sys-apps/dbus
	x11-libs/gtk+:3
	x11-misc/xdotool:=
"
RDEPEND="
	dev-libs/libayatana-appindicator
	${DEPEND}
	virtual/secret-service
	x11-misc/xdg-utils
"
BDEPEND="virtual/pkgconfig"

src_unpack() {
	git-r3_src_unpack
	cd "${S}" || die
	cargo_live_src_unpack
}

src_configure() {
	cargo_src_configure --locked
}

src_install() {
	dobin "$(cargo_target_dir)/anitrack"
	domenu packaging/linux/anitrack.desktop
	doicon -s 1024 packaging/icons/anitrack.png
	einstalldocs
}

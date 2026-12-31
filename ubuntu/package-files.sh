#!/usr/bin/env bash
# Materialize the exact manifest used by both ISO builds and package checks.
set -euo pipefail
AIR=$(realpath -e -- "${1:?Pass the staging directory}")
[[ $AIR != / && -d $AIR/usr/share/furros && -d $AIR/usr/local/bin ]]
(
  cd "$AIR"
  for alias in furros-about furros-customization furros-wallpapers-app furros-de; do
      ln -sfn furros-control-center "usr/local/bin/$alias"
  done
  for p in usr/share/furros/skel usr/local/bin/furros-customization usr/local/bin/furros-de usr/share/applications/furros-customization.desktop usr/share/furros/TERMS.md usr/lib/furros/academy usr/lib/furros/drivers usr/local/bin/furros-drivers usr/local/bin/furros-update \
           usr/local/bin/furros-report usr/local/bin/furros-session-report usr/local/bin/furros-report-gui usr/share/applications/furros-report.desktop \
           usr/local/bin/furros-brand usr/local/bin/furros-firstrun usr/local/bin/furros-wallpaper \
           usr/local/bin/furros-set-wallpaper usr/local/bin/furros-wallpapers-app usr/local/bin/furros-pacman-hint \
           usr/lib/furros/wallpapers usr/local/bin/furros-academy usr/local/bin/furros-welcome \
           usr/local/bin/furros-labwc-fix usr/local/bin/furros-about usr/local/bin/furros-lapa \
           usr/lib/furros/furros-artists usr/share/applications/furros-artists.desktop \
           usr/share/applications/furros-about.desktop etc/xdg/autostart/furros-lapa.desktop \
           etc/xdg/autostart/furros-wallpaper-cosmic.desktop etc/systemd/resolved.conf.d/80-furros-privacy.conf \
           usr/local/bin/furros-control-center usr/share/applications/furros-control-center.desktop usr/share/applications/furros-section-*.desktop \
           usr/lib/furros/install-apps usr/lib/furros/install-desktop etc/systemd/system/furros-apps.service \
           usr/lib/furros/xfce-wallpaper.sh usr/lib/furros/x11-output.sh usr/lib/furros/update-center/center usr/lib/furros/update-center/furros-update-dialog usr/lib/furros/update-center/release_channel usr/lib/furros/update-center/update_journal usr/lib/furros/update-center/update_safety.sh usr/lib/furros/update-center/update_journal.py usr/lib/furros/update-center/furros-update-v1 usr/share/applications/furros-update-center.desktop \
           etc/apt/apt.conf.d/90furros-branding usr/share/furros-staya usr/share/furros usr/share/backgrounds/furros \
           usr/share/plymouth/themes/furros usr/share/grub/themes/furros usr/share/sddm/themes/furros \
           usr/share/themes/adw-gtk3-dark usr/share/doc/furros-branding/adw-gtk3 \
           usr/share/color-schemes/FurrOS.colors usr/share/konsole/FurrOS.profile usr/share/konsole/FurrOS.colorscheme \
           usr/share/fonts/furros usr/share/pixmaps/furros.png usr/share/pixmaps/furros-control-center.png usr/share/applications/furros-academy.desktop \
           usr/share/applications/furros-welcome.desktop usr/share/applications/furros-wallpapers.desktop \
           usr/share/plasma/shells/org.kde.plasma.desktop/contents/updates/furros-defaults.js \
           etc/xdg/autostart/furros-firstrun.desktop etc/xdg/autostart/furros-polkit-agent.desktop \
           etc/sysctl.d/80-furros-performance.conf etc/fonts/local.conf etc/firefox/pref/furros-smooth.js \
           etc/xdg/kdeglobals etc/xdg/kwinrc etc/xdg/baloofilerc \
           etc/grub.d/11_furros_safe_graphics etc/grub.d/45_furros_power etc/xdg/fastfetch etc/xdg/konsolerc \
           etc/xdg/ksplashrc etc/xdg/kcminputrc usr/share/icons/FurrOS usr/share/sounds/furros \
           etc/profile.d/furros-cursor.sh etc/profile.d/furros-terminal.sh etc/profile.d/furros-vm-graphics.sh \
           etc/profile.d/furros-desktop.sh usr/local/bin/furros-desktop \
           usr/lib/systemd/user-environment-generators/60-furros-vm-graphics usr/local/bin/furros-gpu-soft \
           usr/local/bin/furros-picom usr/share/plasma/look-and-feel/org.furros.desktop etc/furros/bashrc \
           usr/local/bin/furros-hypr-lua usr/share/wallpapers/FurrOS* usr/share/plasma/avatars/furros-* \
           usr/share/pixmaps/faces/furros-* etc/dconf/db/gdm.d/01-furros etc/dconf/profile/gdm \
           etc/systemd/user/furros-update-check.service \
           etc/systemd/user/furros-update-check.timer etc/systemd/user/timers.target.wants; do
      [[ -e $p ]] && echo "/$p"
  done
  for i in usr/share/icons/hicolor/*/apps/furros.png; do [[ -e $i ]] && echo "/$i"; done
) > "$AIR/usr/share/furros/files.list"

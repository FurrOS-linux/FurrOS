# Проигрыватели живых обоев

Рецепты собирают `mpvpaper` для Hyprland, Sway, Niri и COSMIC, `xwinwrap-git` для X11 и Smart Video Wallpaper Reborn для KDE Plasma. Загружаются архивы исходников по полному SHA коммита, а `makepkg` проверяет SHA-256 каждого архива. Ревизия пакетов `pkgrel=2` обновляет прежние сборки с той же версией.

| Пакет | Исходники |
|---|---|
| `mpvpaper` | [1.9](https://github.com/GhostNaN/mpvpaper/tree/131a52c266d25262c62b85f52a4a978cafae6ee2) |
| `xwinwrap-git` | [r20.539fc47](https://github.com/takase1121/xwinwrap/tree/539fc47e1dcb001bac7b2697924bb75e98bbb77c) |
| `plasma6-wallpapers-smart-video-wallpaper-reborn` | [2.16.0](https://github.com/luisbocanegra/plasma-smart-video-wallpaper-reborn/tree/616c6ee8b3c950a9ab3d4ecde0ec0e61b0114fd3) |

Установите зависимости в чистой среде Arch Linux x86-64 с тем же снимком репозиториев, который используется для ISO. Запустите сборку из корня репозитория от непривилегированного пользователя.

```bash
sudo pacman -Syu --needed base-devel glibc libglvnd mpv wayland wayland-protocols \
    meson ninja libx11 libxext libxrender kcmutils ki18n knighttime libplasma \
    libstdc++ plasma-workspace qt6-declarative qt6-multimedia qt6-multimedia-ffmpeg \
    cmake extra-cmake-modules gettext

export SOURCE_DATE_EPOCH=$(git log -1 --format=%ct)
export PKGDEST=$(mktemp -d)
build_dir=$(mktemp -d)

for recipe in packages/wallpaper-players/*/PKGBUILD; do
    package=$(basename "$(dirname "$recipe")")
    mkdir "$build_dir/$package"
    cp "$recipe" "$build_dir/$package/"
    (
        cd "$build_dir/$package"
        makepkg --cleanbuild --clean --noconfirm
    )
done

for package in "$PKGDEST"/*.pkg.tar.zst; do
    pacman -Qip "$package"
done
printf 'Каталог пакетов: %s\n' "$PKGDEST"
```

Для включения в подписанный репозиторий передайте путь к этому каталогу через `FURROS_WALLPAPER_PLAYERS_DIR`. Рядом с пакетами сохраняйте ссылки на соответствующие исходники и рецепты. KDE-пакет содержит нативный QML-модуль, поэтому собирается для `x86_64`.

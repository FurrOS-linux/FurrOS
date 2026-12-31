<div align="center">

<img src="brand/furros-logo.png" alt="FurrOS" width="120" />

# FurrOS 1.0-beta5

[Русский](README.md) · [English](README.en.md) · [Deutsch](README.de.md) · [Polski](README.pl.md) · **Español**

</div>

FurrOS es una distribución Linux para equipos x86_64. Inicia una sesión Live para probar el equipo y elegir el escritorio en el instalador.

**PRUEBA BETA ABIERTA** · [Cambios y pruebas de instalación (en ruso)](docs/1.0-beta5.md)

En esta rama preparamos la versión 1.0-beta5. Los enlaces de descarga de abajo corresponden a la versión publicada 4.7.

**Versión estable de la serie beta de FurrOS 1.0** · [Novedades de 4.7](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.7) · [Instalación y verificación de firmas](INSTALL.md)

## Descargar FurrOS 1.0 Beta 4.7

[furros.xyz](https://furros.xyz/download.html?lang=es) · [furros.ru](https://furros.ru/download.html?lang=es) · [furros.online](https://furros.online/download.html?lang=es) · [status.furros.ru](https://status.furros.ru/)

- **[Arch Lite](https://furros.xyz/download.html?lang=es)** — elige el escritorio y las aplicaciones durante la instalación en línea. Necesitas una memoria USB de al menos 4 GB.
- **[Arch Offline](https://furros.xyz/download.html?lang=es)** — instala Xfce y Firefox sin conexión a Internet. Necesitas una memoria USB de al menos 8 GB.

Las instalaciones nuevas incluyen Linux, Zen, LTS y CachyOS. Elige el kernel predeterminado durante la instalación. Los demás estarán disponibles en el menú de arranque.

### [FurrOS Downloader · Windows](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Downloader-4.7-1.2.0.exe)

Elige la imagen y la carpeta de destino. Espera a que termine la verificación SHA-256 antes de grabar la ISO en la memoria USB. En equipos UEFI compatibles también puedes probar el arranque experimental en modo Live desde el disco interno.

[SHA-256](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Downloader-4.7-1.2.0.exe.sha256) · [OpenPGP](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Downloader-4.7-1.2.0.exe.sig) · [SignPath](https://furros.xyz/code-signing.html)

El EXE tiene un certificado de prueba de SignPath. Windows puede mostrar una advertencia sobre el editor. Comprueba la suma y la firma OpenPGP antes de ejecutarlo.

## Actualizar una instalación de FurrOS Arch

Haz una copia de seguridad, inicia el sistema de forma normal y [verifica la firma del script](INSTALL.md). Esta migración solo es compatible con Arch.

[FurrOS-Migrate-to-4.7.sh](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Migrate-to-4.7.sh) · [SHA-256](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Migrate-to-4.7.sh.sha256) · [OpenPGP](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/FurrOS-Migrate-to-4.7.sh.sig)

~~~bash
sudo bash ./FurrOS-Migrate-to-4.7.sh --check
~~~

Si la comprobación es correcta, repite el comando sin `--check`. Se conservan los kernels instalados. En 4.7 usa `furros-update` para las actualizaciones habituales.

---

La primera implementación de la instalación de Zapret2 y TG WS Proxy es de [@lastzwein](https://github.com/lastzwein) ([PR #46](https://github.com/FurrOS-linux/FurrOS/pull/46)).

Nuestra [compilación local de linux-cachyos](kernel/linux-cachyos/) usa el kernel, la configuración y el PKGBUILD de [CachyOS](https://github.com/CachyOS/linux-cachyos).

[furros.xyz](https://furros.xyz/) · [Telegram](https://t.me/FurrOS_Linux) · [Discord](https://discord.gg/ZA3GuBYKwG)

[Artistas de FurrOS](https://furros.ru/artists.html?lang=es) · LapaLilPup · Typh · Ash · Dentola · cobac228_16982 · Chromeble2S

DMCA — [briancarter8653526@gmail.com](mailto:briancarter8653526@gmail.com) · [dmca@furros.ru](mailto:dmca@furros.ru)

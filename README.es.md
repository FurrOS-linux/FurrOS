<div align="center">

<img src="brand/furros-logo.png" alt="FurrOS" width="120" />

# FurrOS 1.0 Beta 4.6

[Русский](README.md) · [English](README.en.md) · [Deutsch](README.de.md) · [Polski](README.pl.md) · **Español**

</div>

FurrOS es una distribución Linux para equipos x86_64. Inicia una sesión Live para probar el equipo y elegir el escritorio en el instalador.

**Versión actual: FurrOS 1.0 Beta 4.6.** El número 4.6 identifica una entrega de la serie beta de FurrOS 1.0, no una versión principal independiente llamada FurrOS 4.6. RC4 se ha incorporado al canal estable de la beta y se ha publicado como Latest. FurrOS 1.0 sigue en fase beta. Si ya tienes RC4, no necesitas reinstalar.

**[Novedades de FurrOS 1.0 Beta 4.6](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.6-rc4)** · [Resultados de las pruebas](docs/4.6-checks.md)

## Descargas

| Canal | Ediciones | Conexión a Internet |
| --- | --- | --- |
| [Actual · 1.0 Beta 4.6](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.6-rc4) | Ubuntu 26.04 LTS para empezar o Arch Linux para quien prefiera actualizaciones continuas | Ubuntu y Arch Offline permiten instalar Xfce sin conexión. Arch Lite y los paquetes adicionales en línea requieren Internet |
| [Anterior · 1.0 Beta 4.3.2.1 R4b](https://github.com/FurrOS-linux/FurrOS/releases/tag/v1.0-beta.4.3.2.1-r4) | Arch Offline o Arch Lite, de menor tamaño | Offline incluye Xfce y Firefox. Lite descarga los paquetes durante la instalación |

[Estado de los servidores](https://status.furros.ru/) · [Guía de compilación](BUILD.md)

## Instalación desde Windows

1. Descarga [FurrOS Downloader para Windows](https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.6-rc4/FurrOS-Downloader-4.3.2.1-4.6.exe). Elige la entrega actual 1.0 Beta 4.6, la base Ubuntu o Arch y la carpeta de destino.
2. Espera a que termine la verificación SHA-256. Graba la imagen en una memoria USB o inicia la sesión Live desde el disco interno en equipos UEFI compatibles. Esta última opción es experimental.
3. Haz una copia de seguridad antes de modificar las particiones. Para conservar Windows, elige espacio sin asignar o reduce una partición NTFS compatible. Revisa los cambios antes de confirmarlos.

El EXE de FurrOS 1.0 Beta 4.6 enlazado usa un certificado de prueba de SignPath. Windows puede mostrar una advertencia sobre el editor. Encontrarás las sumas de verificación y las firmas en la página de la versión. Las [pruebas de instalación junto a Windows](docs/windows-live-qa.md) se hicieron en discos NTFS virtuales. Quedan pendientes las pruebas con Windows instalado, BitLocker y el reinicio en Windows. [Política de firma de código](https://furros.xyz/code-signing.html).

## Novedades de FurrOS 1.0 Beta 4.6

Las dos ediciones Live usan Xfce y el mismo instalador escrito en Rust, ahora también en alemán. Desde el centro de control puedes actualizar el sistema, comprobar los controladores y añadir otros escritorios. Guarda tu trabajo, cierra la sesión y elige el nuevo escritorio en la pantalla de acceso. COSMIC y Niri son opcionales en Ubuntu. Deepin DDE está disponible en Arch.

## Actualización

Ejecuta `furros-update` para actualizar desde los repositorios configurados. Si están vinculados a una versión concreta, es posible que no cambie la versión de FurrOS. Consulta las guías de [actualización a 1.0 Beta 4.6](docs/4.6.md#обновление), [versiones antiguas](tools/migration/README.md) y [migración a R4b](tools/migration/R4.md). Para cambiar entre Arch y Ubuntu hay que instalar desde una ISO.

La primera implementación de la instalación de Zapret2 y TG WS Proxy es de [@lastzwein](https://github.com/lastzwein) ([PR #46](https://github.com/FurrOS-linux/FurrOS/pull/46)).

Nuestra [compilación local de linux-cachyos](kernel/linux-cachyos/) usa el kernel, la configuración y el PKGBUILD de [CachyOS](https://github.com/CachyOS/linux-cachyos).

[furros.xyz](https://furros.xyz/) · [Telegram](https://t.me/FurrOS_Linux) · [Discord](https://discord.gg/ZA3GuBYKwG)

[Artistas de FurrOS](https://furros.ru/artists.html?lang=es) · LapaLilPup · Typh · Ash · Dentola · cobac228_16982 · Chromeble2S

DMCA — [briancarter8653526@gmail.com](mailto:briancarter8653526@gmail.com) · [dmca@furros.ru](mailto:dmca@furros.ru)

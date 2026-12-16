"""Dedicated Windows preview executable."""
import sys

if __name__ == "__main__":
    if sys.platform == "win32" and len(sys.argv) == 6 and sys.argv[1] == "--usb-worker":
        from furros_dl_winusb import worker_main
        sys.exit(worker_main(*sys.argv[2:]))
    import furros_dl_live as live
    live.DIRECT = True
    from furros_downloader_gui import main
    main(preview=True)

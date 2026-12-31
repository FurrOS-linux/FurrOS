# Архив подготовки предрелиза FurrOS 4.6

Для текущего выпуска используйте [порядок сборки и проверки 4.7](4.7.md#контроль-сборки). Старые задания и имена файлов ниже относятся к архивному процессу.

> Архивная инструкция для серии 4.6. Для [кандидата Arch 4.7](4.7.md) изменились набор образов, манифест и порядок проверки.

Публикация предназначена для кандидата `v1.0-beta.4.6-rcN` с флагом **Pre-release**. Ветка `main` и тег должны указывать на один проверенный коммит. Не перемещайте существующие теги. Стабильный выпуск остаётся доступен как Latest.

## Сборка

1. Выберите новый номер RC в `tools/migration/preview-tag` до сборки пакетов. Зафиксируйте значения `VERSION`, версий обеих программ Rust, версий пакетов и `SOURCE_DATE_EPOCH`. Все промежуточные каталоги, виртуальные диски, ключи и кэши храните вне Git.
2. Соберите пакеты и образы Arch Lite, Arch Offline и Ubuntu по [инструкции](../BUILD.md). Для каждого дистрибутива используйте его менеджер пакетов. Подтвердите подписи баз и пакетов, проверьте содержимое Live и установленной системы. Убедитесь, что исполняемый файл Центра управления входит в `furros-branding`.
3. Подготовьте подписанные исходные наборы Arch и оба репозитория обновлений. `tools/update_feeds.py ARCH_DIR APT_DIR NEW_DIR` проверяет метаданные и формирует списки файлов. Сверьте `tools/arch-inputs-1.0-beta.4.6.json` и `tools/update-assets-1.0-beta.4.6.json` с итоговыми байтами. Для Lite и Offline нужны отдельные архивы сборки даже при одинаковых версиях пакетов.
4. Подпишите полные ISO ключом проекта. Из каталога с ISO, `.sha256` и `.sig` соберите части командой ниже. Пути заданы переменными. Каталог `ASSETS` и файл `PINS` должны быть новыми.

~~~bash
python3 tools/stage_preview.py "$BUNDLE" "$ASSETS" --keyring "$ISO_KEYRING" \
  --tag "$(cat tools/migration/preview-tag)" --manifest "$PINS"
~~~

Сверьте новый список с `tools/images-1.0-beta.4.6.json` и обновите его перед сборкой EXE. Он содержит размеры, SHA-256 образов и частей, а также контрольные фрагменты для проверки зеркал.

5. [Соберите единый загрузчик](../BUILD.md#загрузчик-для-windows) и `FurrOS-Migrate-to-4.6.sh`. Название загрузчика в выпуске должно быть `FurrOS-Downloader-4.3.2.1-4.6.exe`. Для мигратора требуется ранее проверенный архив перехода на 4.3, его отдельная подпись и открытый ключ. Для новой версии подпишите конечные байты обеих программ ключом ISO. При использовании SignPath сначала завершите подпись Authenticode, затем рассчитывайте хеши и создавайте отдельные подписи GPG.

~~~bash
bash tools/migration/build-46.sh "$MIGRATION_43" "$ASSETS/FurrOS-Migrate-to-4.6.sh"
~~~

## Проверка до выгрузки

В `ASSETS` положите части всех трёх ISO, контрольные суммы и подписи полных образов, файлы обоих репозиториев и архивы Arch. Для EXE и скрипта положите сам файл, `.sha256` и `.sig`. Подкаталоги, пустые файлы, ссылки и посторонние файлы отклоняются. Отчёт сохраните отдельно.

~~~bash
python3 tools/verify_preview_stage.py "$ASSETS" --report "$REPORT"
~~~

Проверка сверяет хеши обновлений с файлом выпуска, проверяет подписи программ и читает каждый ISO из частей по порядку, без запуска или монтирования. По завершении она выводит команду миграции с точным тегом и SHA-256. Ссылка заработает после публикации.

Проверяйте установку на чистом виртуальном диске и рядом с тестовым NTFS. Сохраняйте журналы и сверяйте контрольные данные на ESP и NTFS после загрузки без ISO. Для проверки Windows нужен отдельный стенд с установленной системой. Фиксируйте отдельно результаты загрузки Live, установки, первого входа, повторного обновления и проверки загрузчика.

## Проверка зеркал обновлений

В дереве 4.7 RC2 утилита `verify_update_mirrors` из `tools/rust-tools` без флага версии по-прежнему проверяет пару каналов 4.6. Для локального стенда с Arch 4.7 выберите проверяемый набор явно. Нужен [curl 8.4 или новее](https://curl.se/docs/manpage.html#--max-filesize), в том числе для ограничения ответа без известного размера.

~~~bash
cargo build --locked --release --manifest-path tools/rust-tools/Cargo.toml --bin verify_update_mirrors --bin mirror_status
tools/rust-tools/target/release/verify_update_mirrors --local-port 8080 --stable-47
tools/rust-tools/target/release/verify_update_mirrors --local-port 8080 --candidate-47
~~~

Первая команда проверки сверяет `/repo/1.0-beta.4.7/x86_64` и `/repo/x86_64` с архивом 4.7. Вторая дополнительно проверяет отдельный каталог `/repo/1.0-beta.4.7-rc2/x86_64`. Для неё нужен утверждённый файл `tools/arch-inputs-1.0-beta.4.7-rc2.json`. Без него проверка завершается до запросов. При заданном `CARGO_TARGET_DIR` ищите программы в его подкаталоге `release`. Флаг `--metadata-only` пропускает пакеты. Сверка байтов по описи дополняет проверку подписей при подготовке репозитория.

Для страницы образов используйте `mirror_status КАТАЛОГ` с уже созданным каталогом. Команда опрашивает три зеркала по HTTPS и атомарно заменяет локальный `index.html`. Нужны GNU date, поддержка HTTPS в curl и проверенная опись `tools/images-1.0-beta.4.7.json` или её копия через `--manifest`. Проверяются три фрагмента по 4096 байт каждого ISO. Отметка «Только целиком» означает, что сервер объявил ожидаемый размер и проигнорировал Range. Перед выдачей образа отдельно проверьте подпись и полную сумму.

### Прежние выпуски

Подготовьте каталог `repo/1.0-beta.4.6` через `tools/update_feeds.py`. Сначала раздайте каталог на стенде. Убедитесь, что все файлы этого кандидата доступны целиком. Старые каналы продолжают отдавать свои версии, пока не принято отдельное решение о переходе.

~~~bash
python3 tools/verify_update_mirrors.py --local-port 8080
~~~

Для перевода пользователей Arch на обычный `furros-update` одного нового каталога недостаточно. В старом списке серверов должен первым отвечать источник с полным набором пакетов 4.6. Если первым идёт закреплённый выпуск GitHub, смените канал через единый скрипт. Системы Ubuntu 4.5 с локальным APT также требуют подключения канала.

Старый ISO может установить локальную базу pacman с датой новее серверной. Две разные базы из воспроизводимых архивов также могут получить одну дату. При условном запросе сервер иногда возвращает `304` для старой базы и `200` для новой подписи. В такой паре подпись справедливо отклоняется. Для изменяемых индексов и их подписей в существующем блоке Nginx отключите условную выдачу. Сохраните действующие ограничения доступа и настройки заголовков. Пример для выделенного узла с корнем в каталоге над `repo` приведён ниже.

~~~nginx
location ~ ^/repo/(?:1\.0-beta\.4(?:\.[0-9]+)*/)?x86_64/furros\.(?:db|files)(?:\.sig)?$ {
    if_modified_since off;
    etag off;
    add_header Last-Modified "" always;
    add_header Cache-Control "no-store" always;
}
~~~

Даже при ответе `200` libcurl может отбросить индекс по дате `Last-Modified`, если локальная база новее. Поэтому для четырёх файлов индексов и подписей зеркала убирают и этот заголовок. На стенде переключите только тестовый путь R4b на полный проверенный каталог Arch. Команда ниже сверяет байты с манифестом и отправляет условные запросы с датой клиента.

~~~bash
python3 tools/verify_update_mirrors.py --local-port 8080 --rollout 1.0-beta.4.3.2.1
~~~

Повторите для каждого переводимого пути. При обновлении `furros-mirrorlist` может переключить систему на `/repo/x86_64`. Если этот адрес отдаёт 404 или старые данные, первый запуск `furros-update` установит новую версию, а следующий завершится ошибкой или получит старый индекс. Поэтому `--rollout` проверяет и выбранный путь, и `/repo/x86_64`. Вариант `--rollout rolling` проверяет только общий путь. До согласованной смены общего канала для 4.6 используйте отдельный адрес и единый скрипт перехода. Публикуйте полный каталог одной операцией и сохраняйте предыдущую версию для отката. На каждом зеркале очистите кэш именно этих индексов и подписей, включая CDN. Проверьте уже опубликованный канал командой `python3 tools/verify_update_mirrors.py`. Без параметров она скачивает все пакеты с трёх зеркал. Для быстрой проверки доступны `--metadata-only` и `--host furros.xyz`. Отключать проверку подписей pacman нельзя.

## Мониторинг образов

Сначала проверьте все три ISO на каждом зеркале. Сервис сверяет размеры и SHA-256 трёх участков каждого образа. Полную проверку ISO проводите отдельно.

1. Установите `tools/mirror_status.py` как `/usr/local/lib/furros-status.py`, проверенный манифест `tools/images-1.0-beta.4.6.json` как `/usr/local/lib/furros-images-4.6.json`. Обновите юнит из `tools/monitor/furros-status.service`.
2. Выполните `systemctl daemon-reload` и `systemctl start furros-status.service`. Проверьте страницу статуса. В таблице должны быть две стабильные сборки и три образа 4.6 RC2 с результатами по каждому домену.
3. Проверьте ссылки установщика и сайта. Убирать образы прежнего предрелиза можно после переключения ссылок. Сохраните репозитории пакетов, необходимые уже установленным системам.

## Публикация на GitHub

1. После тестов подпишите коммит и тег. Создайте черновик предрелиза, загрузите проверенные файлы и добавьте команду миграции из отчёта в описание без изменений. Проверьте название, список изменений, ограничения и все ссылки.
2. Из пустой папки запустите `python3 /path/to/tools/publish_preview.py DRAFT_ID COMMIT_SHA`. Проверьте сформированный `FurrOS-preview.json` и подпишите его ключом ISO. Загрузите файл и `FurrOS-preview.json.sig` в тот же черновик. Закрытый ключ остаётся вне CI.
3. Дождитесь успешного завершения всех проверок для текущего коммита `main`. Запустите **Publish signed FurrOS preview** с числовым ID черновика. Для автоматического запуска после последней проверки можно заранее задать `FURROS_PREVIEW_DRAFT_ID`. После публикации очистите переменную.
4. Подтвердите доступ без авторизации, выбор обеих версий в EXE, загрузку каждого ISO и получение подписанных обновлений со всех заявленных источников. Работа со старым каналом проверяется отдельно. Замена файлов, описания, тега или коммита требует повторной проверки и подписи.

## Доверенная подпись в Windows

Первый переход с тестовой подписи выполняется вручную. После выдачи сертификата настройте защищённое окружение `windows-combined-release`, секрет `SIGNPATH_API_TOKEN` и переменную `COMBINED_PUBLISHER_SHA256` со значением SHA-256 DER сертификата издателя в нижнем регистре. Тег `downloader-combined/vX.Y.Z` должен совпадать с `src/downloader/VERSION.combined`. Автообновление требует действительной подписи и совпадения отпечатка. При замене сертификата понадобится ручной переход.
## Automatic ISO mirror sync

The Arch and Ubuntu ISO workflows attach the 700 MiB shards and checksums as
`furros-iso-parts-*` and `furros-ubuntu-iso-parts` artifacts. Production signing
and the sealed draft checks still apply before release publication.
Pass the unpacked artifact directories to `stage_preview.py` with repeated
`--built-parts` options. In this mode the bundle only needs the detached
production ISO signatures. Staging verifies the concatenated parts before
creating the release inventory.

The stable mirror selects 4.7 even from a checkout for 4.7 RC2. It rejects
a candidate tag, draft or prerelease before staging files. Use a separate
directory for any test export. Do not copy RC files into the stable index.

On each download mirror, run the following command as the account that owns
the downloads directory, using Python 3.11+ and `gpgv`. The directory must be
the one served as `/downloads/` on that site.

```sh
python3 /opt/furros/tools/sync_iso_mirror.py /srv/furros/downloads
```

The Rust version uses the same arguments. Build it from the checkout with
`cargo build --release --locked --manifest-path tools/rust-tools/Cargo.toml --bin sync_iso_mirror`.
It needs `curl`, `gpg`, `gpgv` and the public keys in this checkout. Run one
implementation per directory. The optional `--direct` also verifies the Windows
downloader and the migrator before updating `releases/current.json`. Test in a
separate directory first. Both implementations recheck cached bytes.

Schedule the command with a systemd timer or cron every five minutes. Use
`flock` for cron to avoid overlapping transfers. The mirror verifies the
release seal, each part's SHA-256, and the reconstructed ISO's SHA-256 and
OpenPGP signature with the pinned FurrOS key. The website reads
`/downloads/iso-current.json`, which is replaced atomically once all editions
are ready. Serve that index with `Cache-Control: no-cache`. Versioned paths
under `/downloads/iso/` contain the full ISO, parts, checksum and signature.
Retain previous revisions for active downloads. Budget disk space for the
parts and reconstructed ISOs for each retained revision.

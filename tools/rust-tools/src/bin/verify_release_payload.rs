//! Check the Live build, the packaged updater and the optional FurrBoot payload.
use anyhow::{bail, ensure, Context, Result};
use furros_build_tools::{
    checkout,
    payload::{self, Options, Repository},
};
use std::{env, path::PathBuf, process::ExitCode};

const HELP: &str = "Usage: verify_release_payload (--root DIR | --iso IMAGE) --version RELEASE
  --repository-version RELEASE    Pin the package version for a QA image
  --repository any|signed|source   Default: signed for ISO, any for root
  --checkout DIR                  Release checkout for source comparisons
  --against-checkout              Compare Live files and translations
  --against-staging DIR           Compare the ISO with preverified staging
  --native-extractor PATH         Use a separate extract_live_root binary
  --require-furrboot              Require the signed FurrBoot package
  --furrboot-efi FILE             Match FurrBoot against a tested EFI image
  --local-furrboot                Require the exact local EFI on a disposable offline build
  --check-published               Verify published indexes and stable mirrors";
struct Cli {
    root: Option<PathBuf>,
    iso: Option<PathBuf>,
    staging: Option<PathBuf>,
    extractor: Option<PathBuf>,
    options: Options,
}
fn parse(mut args: impl Iterator<Item = String>) -> Result<Cli> {
    let (mut root, mut iso, mut staging, mut extractor) = (None, None, None, None);
    let mut options = Options {
        version: String::new(),
        repository_version: None,
        checkout: checkout(),
        repository: Repository::Any,
        against_checkout: false,
        require_furrboot: false,
        expected_efi: None,
        local_furrboot: false,
        published: false,
    };
    let mut repository = None;
    while let Some(arg) = args.next() {
        let (key, inline) = arg
            .split_once('=')
            .map_or((arg.as_str(), None), |(k, v)| (k, Some(v.to_owned())));
        let value = || {
            inline
                .or_else(|| args.next())
                .filter(|v| !v.is_empty() && !v.starts_with("--"))
                .with_context(|| format!("Missing value for {key}"))
        };
        match key {
            "--root" => root = Some(PathBuf::from(value()?)),
            "--iso" => iso = Some(PathBuf::from(value()?)),
            "--version" => options.version = value()?,
            "--checkout" => options.checkout = value()?.into(),
            "--against-staging" => staging = Some(PathBuf::from(value()?)),
            "--native-extractor" => extractor = Some(PathBuf::from(value()?)),
            "--repository-version" => options.repository_version = Some(value()?),
            "--furrboot-efi" => options.expected_efi = Some(value()?.into()),
            "--repository" => {
                repository = Some(match value()?.as_str() {
                    "any" => Repository::Any,
                    "signed" => Repository::Signed,
                    "source" => Repository::Source,
                    _ => bail!("Expected --repository any, signed or source"),
                })
            }
            "--against-checkout" if key == arg => options.against_checkout = true,
            "--require-furrboot" if key == arg => options.require_furrboot = true,
            "--local-furrboot" if key == arg => options.local_furrboot = true,
            "--check-published" if key == arg => options.published = true,
            _ => bail!("Unexpected argument {arg}"),
        }
    }
    ensure!(
        iso.is_some() != root.is_some(),
        "Specify either --root or --iso"
    );
    ensure!(!options.version.is_empty(), "--version is required");
    ensure!(
        extractor.is_none() || iso.is_some(),
        "--native-extractor requires --iso"
    );
    ensure!(
        staging.is_none() || iso.is_some(),
        "--against-staging requires --iso"
    );
    options.repository = repository.unwrap_or(if iso.is_some() {
        Repository::Signed
    } else {
        Repository::Any
    });
    ensure!(
        !options.local_furrboot
            || (options.expected_efi.is_some()
                && !options.published
                && options.repository == Repository::Signed),
        "--local-furrboot needs --furrboot-efi and a signed, unpublished repository"
    );
    Ok(Cli {
        root,
        iso,
        staging,
        extractor,
        options,
    })
}
fn main() -> ExitCode {
    if env::args()
        .skip(1)
        .any(|a| matches!(a.as_str(), "-h" | "--help"))
    {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    let cli = match parse(env::args().skip(1)) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}\n{HELP}");
            return ExitCode::from(2);
        }
    };
    let report = if let Some(file) = cli.iso {
        payload::inspect_iso(
            &file,
            &cli.options,
            cli.staging.as_deref(),
            cli.extractor.as_deref(),
        )
    } else {
        payload::inspect(&cli.root.unwrap(), &cli.options, false)
    };
    match report {
        Ok(report) => {
            println!("{report:#}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Invalid release payload: {error:#}");
            ExitCode::FAILURE
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn iso_must_be_signed_by_default() {
        let cli = |args: &str| parse(args.split_whitespace().map(str::to_owned));
        assert_eq!(
            cli("--iso a --version b").unwrap().options.repository,
            Repository::Signed
        );
        assert_eq!(
            cli("--root=a --version=b").unwrap().options.repository,
            Repository::Any
        );
        for bad in [
            "--root a --version b --iso a",
            "--iso a",
            "--version v",
            "--root r --version b --native-extractor p",
            "--root r --against-staging s --version v",
            "--iso a --repository test --version b",
            "--root a --version b --require-furrboot=off",
            "--iso a --version b --local-furrboot",
            "--iso a --version b --local-furrboot --furrboot-efi test --check-published",
            "--iso a --version b --local-furrboot --furrboot-efi test --repository source",
            "--root a --version b --local-furrboot --furrboot-efi test",
        ] {
            assert!(cli(bad).is_err(), "{bad}");
        }
    }
}

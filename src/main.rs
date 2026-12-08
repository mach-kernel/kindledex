mod corpus;
mod db;
mod import;
mod io;
mod mobi;
mod probe;
mod release;
mod render;
mod verify;
use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use corpus::Split;
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Repository containing catalog/, benchmark/, and device-test/.
    #[arg(long, global = true, default_value = ".")]
    root: PathBuf,
    /// Kindling 0.46.3 executable.
    #[arg(
        long,
        global = true,
        env = "KINDLING_CLI",
        default_value = "kindling-cli"
    )]
    compiler: PathBuf,
    #[command(subcommand)]
    command: Action,
}

#[derive(clap::Args)]
struct ProbeInputs {
    #[arg(value_enum, default_value = "dev")]
    split: Split,
    /// Use an existing observations TSV in place of the treebank split.
    #[arg(long)]
    observations: Option<PathBuf>,
    #[arg(long, default_value = "dist/current")]
    directory: PathBuf,
}

impl ProbeInputs {
    fn observations(&self) -> Result<PathBuf> {
        if let Some(path) = &self.observations {
            return Ok(path.clone());
        }
        corpus::freeze(self.split)?;
        Ok(self.split.observations())
    }
}

#[derive(Subcommand)]
enum Action {
    /// Fetch pinned inputs, rebuild DuckDB, score and compile both dictionaries.
    Build,
    /// Download missing sources and verify cached copies.
    Fetch,
    /// Write the normalized source records to a new directory.
    Normalize {
        #[arg(default_value = "catalog/data")]
        output: PathBuf,
    },
    /// Replace the dictionary tables in one transaction.
    Ingest {
        #[arg(default_value = "catalog/data")]
        data: PathBuf,
    },
    /// Freeze the selected UD observations and score the DuckDB routes.
    Score {
        #[arg(value_enum, default_value = "dev")]
        split: Split,
    },
    /// Compile and verify both dictionaries from the existing DuckDB catalog.
    Export,
    /// Read every compiled lookup and compare its popup heading with DuckDB.
    Verify {
        #[arg(default_value = "dist/current")]
        directory: PathBuf,
    },
    /// Build the USB kit and check the sample book against both dictionaries.
    Kit,
    /// Check sample lookups and meanings in the selected release.
    Passage,
    /// Report lookup accuracy by document collection on the held-out split.
    BySource,
    /// Build the two-model lookup probe from the Kindling 0.46.3 source tree.
    BuildProbe { source: PathBuf },
    /// Score compiled popup headings with both Kindling device models.
    FirmwareScore {
        #[command(flatten)]
        inputs: ProbeInputs,
        #[arg(long,default_value=probe::DEFAULT_PROBE)]
        probe: PathBuf,
        #[arg(long, default_value = "build/firmware-score.json")]
        output: PathBuf,
    },
    /// Score stock Paperwhite 5 lookups and cache completed probes in DuckDB.
    DeviceScore {
        #[command(flatten)]
        inputs: ProbeInputs,
        #[arg(long, default_value_t = 2)]
        workers: usize,
        #[arg(long, default_value = "build/device-score.json")]
        output: PathBuf,
    },
}

fn main() -> Result<()> {
    let args = Cli::parse();
    std::env::set_current_dir(&args.root).context("open repository root")?;
    anyhow::ensure!(
        Path::new("catalog/reviews.tsv").is_file(),
        "run in the Kindledex repository or pass --root"
    );
    fs::create_dir_all("build")?;
    fs::create_dir_all("dist")?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open("build/pipeline.lock")?;
    lock.lock()?;
    let db = Path::new(db::DB);
    let reviews = Path::new("catalog/reviews.tsv");
    match args.command {
        Action::Build => {
            io::fetch(|_| true)?;
            let temp = tempfile::TempDir::new_in("build")?;
            let data = temp.path().join("data");
            import::normalize(&data)?;
            db::ingest(db, &data, reviews)?;
            corpus::freeze(Split::Dev)?;
            release::export(&args.compiler)
        }
        Action::Fetch => io::fetch(|_| true),
        Action::Normalize { output } => import::normalize(&output),
        Action::Ingest { data } => db::ingest(db, &data, reviews),
        Action::Score { split } => {
            corpus::freeze(split)?;
            db::score(split, split == Split::Dev)
        }
        Action::Export => {
            io::fetch(|name| name.ends_with("-dev.conllu"))?;
            corpus::freeze(Split::Dev)?;
            release::export(&args.compiler)
        }
        Action::Verify { directory } => verify::both(
            db,
            &directory,
            &release::compiler(&args.compiler)?,
            Path::new("build/readback.json"),
        ),
        Action::BySource => probe::by_source(),
        Action::BuildProbe { source } => probe::build(&source),
        Action::FirmwareScore {
            inputs,
            probe,
            output,
        } => probe::firmware(
            &inputs.observations()?,
            &release::compiler(&args.compiler)?,
            &probe,
            &inputs.directory,
            &output,
        ),
        Action::DeviceScore {
            inputs,
            workers,
            output,
        } => probe::device(
            &inputs.observations()?,
            &release::compiler(&args.compiler)?,
            &inputs.directory,
            workers,
            &output,
        ),
        Action::Kit => release::kit(&args.compiler),
        Action::Passage => verify::passage(
            Path::new("dist/current"),
            &release::compiler(&args.compiler)?,
            Path::new("dist/kindledex-test.mobi"),
        ),
    }
}

use super::*;

fn distribution(mut samples: Vec<f64>) -> Result<Distribution> {
    if samples.is_empty() || samples.iter().any(|v| !v.is_finite() || *v < 0.0) {
        return Err(invalid("采样为空或有无效耗时。"));
    }
    samples.sort_by(f64::total_cmp);
    let n = samples.len();
    let at = |percent: usize| samples[(n * percent).div_ceil(100) - 1];
    Ok(Distribution {
        count: n,
        median_ms: if n % 2 == 1 {
            samples[n / 2]
        } else {
            samples[n / 2 - 1] / 2.0 + samples[n / 2] / 2.0
        },
        p95_ms: at(95),
        p99_ms: at(99),
        worst_ms: samples[n - 1],
    })
}
fn sample_csv(
    bytes: &[u8],
    kind: Metric,
    pid: Option<u32>,
    vanilla: bool,
) -> Result<(Distribution, String)> {
    let mut csv = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(bytes);
    let columns = csv.headers().map_err(error)?.clone();
    let names: &[&str] = match (kind, vanilla) {
        (Metric::ClientTick | Metric::ServerTick, true) if columns.iter().any(|v| v == "@tick") => {
            &["ticktime"]
        }
        (Metric::FrameTime, false) => &["MsBetweenPresents", "FrameTime", "frame_time_ms"],
        (Metric::ClientTick, false) => &["client_tick_ms"],
        (Metric::ServerTick, false) => &["server_tick_ms"],
        _ => return Err(invalid("这份采样没有对应的指标。")),
    };
    let col = columns
        .iter()
        .position(|h| names.contains(&h))
        .ok_or_else(|| invalid("没有对应指标，不能推测单位或把 tick 当成帧时间。"))?;
    let process = columns.iter().position(|h| h == "ProcessID" || h == "PID");
    let mut values = Vec::new();
    for record in csv.records() {
        let row = record.map_err(error)?;
        if let Some(i) = process {
            let actual: u32 = row[i].parse().map_err(error)?;
            if Some(actual) != pid {
                continue;
            }
        }
        let value: f64 = row[col].parse().map_err(error)?;
        values.push(if vanilla { value / 1_000_000.0 } else { value });
    }
    let measurement = format!(
        "{}:{}",
        if vanilla {
            "minecraft_tick_ns"
        } else if process.is_some() {
            "process_csv_ms"
        } else {
            "selected_csv_ms"
        },
        &columns[col]
    );
    Ok((distribution(values)?, measurement))
}
fn latest_profile(root: &Path) -> Result<PathBuf> {
    let dir = checked_under(root, Path::new("debug/profiling"))?;
    let mut result = None;
    for row in fs::read_dir(dir).map_err(error)? {
        let row = row.map_err(error)?;
        if row.file_type().map_err(error)?.is_file()
            && row.path().extension().is_some_and(|e| e == "zip")
        {
            if result.is_some() {
                return Err(invalid("该次运行有多份 F3+L 采样，请明确选择。"));
            }
            result = Some(row.path());
        }
    }
    result.ok_or_else(|| invalid("该次运行尚未生成 F3+L 采样包。"))
}
fn profile_bytes(file: &Path, metric: Metric) -> Result<Vec<u8>> {
    let side = match metric {
        Metric::ClientTick => "client",
        Metric::ServerTick => "server",
        _ => return Err(invalid("原版 tick 采样不能作为帧时间。")),
    };
    let mut zip = ylmcl_orchestrator::zip::PackArchive::open(file).map_err(invalid)?;
    let suffix = format!("{side}/metrics/ticking.csv");
    let mut files = zip.names().filter(|name| {
        *name == suffix || name.strip_suffix(&suffix).is_some_and(|p| p.ends_with('/'))
    });
    let name = files
        .next()
        .ok_or_else(|| invalid("采样包内没有所选端的 ticking.csv。"))?
        .to_string();
    if files.next().is_some() {
        return Err(invalid("采样包内有多个同类指标。"));
    }
    drop(files);
    zip.read(&name, 64 << 20).map_err(invalid)
}
impl AppService {
    pub(super) fn capture_metric(
        &self,
        id: &str,
        run: &str,
        scenario: String,
        warm: bool,
        metric: Metric,
        csv: Option<&Path>,
    ) -> Result<MetricSample> {
        self.trial(id)?;
        if scenario.trim().is_empty() || scenario.len() > 512 {
            return Err(invalid("请标明测试场景。"));
        }
        let observed: TrialRun = read_json(&item_path(&self.player_dir(id, "runs")?, run)?)?;
        if observed.trial_id != id || observed.pid.is_none() {
            return Err(invalid("采样必须关联本副本一次实际创建进程的启动。"));
        }
        let (stats, source_digest, measurement) = if metric == Metric::LaunchToProcess {
            (
                distribution(vec![observed.elapsed_ms as f64])?,
                ylmcl_storage::sha1_hex(&serde_json::to_vec(&observed).map_err(error)?),
                "launch_request_to_process_ms".into(),
            )
        } else {
            let root = self.instance(&observed.run_instance_id)?.game_dir;
            let path = match csv {
                Some(path) => path.to_owned(),
                None => latest_profile(&root)?,
            };
            let vanilla = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
            if vanilla
                && !fs::canonicalize(&path)
                    .map_err(error)?
                    .starts_with(fs::canonicalize(root.join("debug/profiling")).map_err(error)?)
            {
                return Err(invalid(
                    "原版采样必须来自这次独立运行自己的 debug/profiling 目录。",
                ));
            }
            let bytes = if vanilla {
                profile_bytes(&path, metric)?
            } else {
                bounded(&path, 64 << 20)?
            };
            let (stats, measurement) = sample_csv(&bytes, metric, observed.pid, vanilla)?;
            (stats, ylmcl_storage::sha1_hex(&bytes), measurement)
        };
        let key = ylmcl_storage::sha1_hex(&serde_json::to_vec(&(run, metric)).map_err(error)?);
        let path = item_path(&self.player_dir(id, "metrics")?, &key)?;
        let sample = MetricSample {
            trial_id: id.into(),
            run: run.into(),
            scenario,
            warm,
            metric,
            stats,
            measurement,
            source_digest,
        };
        if path.is_file() {
            let prior: MetricSample = read_json(&path)?;
            if prior.source_digest == sample.source_digest
                && prior.scenario == sample.scenario
                && prior.warm == sample.warm
            {
                return Ok(prior);
            }
            return Err(invalid(
                "这次运行的同一指标已经登记，不能重复抽样或重新标记预热条件。",
            ));
        }
        insert(&path, &sample)?;
        Ok(sample)
    }
    pub(super) fn compare_metrics(
        &self,
        a: &str,
        b: &str,
        scenario: &str,
        warm: bool,
        metric: Metric,
    ) -> Result<BenchmarkReport> {
        let (left, right) = self.trial_pair(a, b)?;
        if left.environment_digest != right.environment_digest {
            return Err(invalid("两个模板的来源环境不同，不能合并比较。"));
        }
        let mut runtime = None;
        let mut select = |t: &TrialInfo| -> Result<Vec<MetricSample>> {
            let mut within = None;
            let mut selected = Vec::new();
            for sample in list::<MetricSample>(&self.player_dir(&t.id, "metrics")?)? {
                if sample.scenario == scenario && sample.warm == warm && sample.metric == metric {
                    let run: TrialRun =
                        read_json(&item_path(&self.player_dir(&t.id, "runs")?, &sample.run)?)?;
                    if run.inputs_digest != t.prepared_digest {
                        return Err(invalid("运行时输入已不同于准备副本时的条件。"));
                    }
                    let actual = run
                        .runtime_digest
                        .ok_or_else(|| invalid("缺少实际启动条件，仅保留原始采样。"))?;
                    let compare = if matches!(
                        right.spec.change,
                        Some(
                            TrialChange::Java { .. }
                                | TrialChange::Memory { .. }
                                | TrialChange::GarbageCollector { .. }
                        )
                    ) {
                        &mut within
                    } else {
                        &mut runtime
                    };
                    if compare.get_or_insert_with(|| actual.clone()) != &actual {
                        return Err(invalid("采样时的 Java 或启动参数不同，不能混合比较。"));
                    }
                    selected.push(sample);
                }
            }
            Ok(selected)
        };
        let baseline = select(&left)?;
        let variant = select(&right)?;
        let mut kinds = std::collections::BTreeSet::new();
        let mut captures = std::collections::BTreeSet::new();
        for sample in baseline.iter().chain(&variant) {
            kinds.insert(&sample.measurement);
            if !captures.insert(&sample.source_digest) {
                return Err(invalid("同一份采样不能计为两次独立运行。"));
            }
        }
        if kinds.len() > 1 {
            return Err(invalid("两组样本的指标来源或单位不一致。"));
        }
        let median = |v: &[MetricSample]| {
            distribution(v.iter().map(|s| s.stats.p99_ms).collect()).map(|d| d.median_ms)
        };
        let delta = if baseline.len() >= 2 && variant.len() >= 2 {
            Some(median(&variant)? - median(&baseline)?)
        } else {
            None
        };
        Ok(BenchmarkReport {
            baseline,
            variant,
            median_run_p99_delta_ms: delta,
        })
    }
}

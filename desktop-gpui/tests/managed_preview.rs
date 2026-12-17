use std::path::PathBuf;
#[test]
#[ignore = "Opt-in read-only preview against disposable copies of original-directory registrations"]
fn preview_registered_local_sources() {
    let profile = PathBuf::from(std::env::var_os("YLMCL_LOCAL_PREVIEW_QA").unwrap());
    assert!(profile.join(".ylmcl-test-root").is_file());
    let svc = ylmcl_app::AppService::new(ylmcl_app::AppConfig {
        data_dir: Some(profile.clone()),
        ..Default::default()
    })
    .unwrap();
    let rows = svc.list_instances().unwrap().instances;
    assert!(!rows.is_empty());
    let mut seen = 0;
    let mut valid = Vec::new();
    let mut report = String::new();
    for (i, row) in rows.iter().enumerate() {
        assert!(row.id.starts_with("local-"));
        match svc.review_managed_copy(&row.id) {
            Ok(p) => {
                assert!(row.installed);
                report.push_str(&format!(
                    "{}\t{}\t{}\t{}\t{}\n",
                    row.id,
                    p.candidates().count(),
                    p.eligible_bytes(),
                    p.bytes(),
                    p.missing()
                ));
                valid.push((i, p));
                let p = &valid.last().unwrap().1;
                println!(
                    "ROW {i} files {} bytes {} eligible {} size {} missing {}",
                    p.files(),
                    p.bytes(),
                    p.candidates().count(),
                    p.eligible_bytes(),
                    p.missing()
                );
                seen += 1;
            }
            Err(e) => {
                assert!(
                    !row.installed,
                    "unexpected refusal for installed row {i}: {}",
                    e.message
                );
                println!("ROW {i} BLOCKED {}", e.message);
                seen += 1;
            }
        }
    }
    assert_eq!(seen, rows.len());
    for (i, (a, left)) in valid.iter().enumerate() {
        let names = left.candidates().collect::<std::collections::BTreeSet<_>>();
        for (b, right) in &valid[i + 1..] {
            let count = right
                .candidates()
                .filter(|p| p.starts_with("assets/objects/") && names.contains(*p))
                .count();
            if count > 0 {
                println!("PAIR {a} {b} {count}");
                report.push_str(&format!(
                    "pair\t{}\t{}\t{}\n",
                    rows[*a].id, rows[*b].id, count
                ));
            }
        }
    }
    std::fs::File::create_new(profile.join("review.tsv"))
        .and_then(|mut f| std::io::Write::write_all(&mut f, report.as_bytes()))
        .unwrap();
    assert_eq!(svc.list_instances().unwrap().instances.len(), rows.len());
    assert!(!profile.join("managed-sharing").exists());
}

#[test]
#[ignore = "Uses only disposable registration copies, local duplicate detection, no online queries"]
fn scan_registered_selection_offline() {
    let profile = PathBuf::from(std::env::var_os("YLMCL_LOCAL_PREVIEW_QA").unwrap());
    assert!(profile.join(".ylmcl-test-root").is_file());
    let svc = ylmcl_app::AppService::new(ylmcl_app::AppConfig {
        data_dir: Some(profile),
        ..Default::default()
    })
    .unwrap();
    let rows = svc.list_instances().unwrap().instances;
    let ids = rows.iter().map(|v| v.id.clone()).collect();
    let start = std::time::Instant::now();
    let plan = svc.scan_sharing_selection(ids).unwrap();
    let mut counts = std::collections::BTreeMap::new();
    for i in 0..plan.count() {
        let n = plan.participants(i).count();
        assert!(n >= 2);
        if plan.external(i) {
            assert!(!plan.verified(i))
        }
        let item = counts.entry(plan.category(i)).or_insert((0, 0u64, 0));
        item.0 += 1;
        item.1 += plan.savings(i);
        item.2 += usize::from(n > 2);
    }
    println!(
        "{} games, {} groups, {} skipped, {} shared roots, {} linked, {:?}, {:?}",
        rows.len(),
        plan.count(),
        plan.skipped.len(),
        plan.common_roots,
        plan.linked,
        counts,
        start.elapsed()
    );
    assert!(!plan.checked_online());
}

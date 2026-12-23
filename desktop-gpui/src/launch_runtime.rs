//! One launch request from the click to the real process and window observations.
//! This worker has no GPUI handles and cannot update the home selection from an install.
use super::{Event, LaunchWindow, launch_feedback, launch_java, player, server};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::mpsc::UnboundedSender;
use ylmcl_app::AppService;
use ylmcl_contract::{LaunchRequest, LaunchStage, LaunchState};

pub(super) async fn run_game(
    service: Arc<AppService>,
    data: PathBuf,
    intent: launch_java::Intent,
    mode: launch_java::Mode,
    send: &UnboundedSender<Event>,
) -> Result<launch_java::Finish, String> {
    use launch_java::{Finish, Mode};
    use std::sync::atomic::{AtomicBool, Ordering};
    let Some(policy) = server::launch_choice::resolve(data, intent.policy, |choice| {
        let _ = send.send(Event::ServerLaunchChoice(choice));
    })
    .await
    else {
        return Ok(Finish::Ended("已取消本次启动。".into()));
    };
    let mut notice_started = None;
    if cfg!(windows) && policy != LaunchWindow::KeepOpen && service.background_work_is_running() {
        let _ = send.send(Event::BackgroundWorkContinues);
        notice_started = Some(std::time::Instant::now());
    }
    let (settled, mut finished) = tokio::sync::oneshot::channel();
    let (exit_tx, exit_rx) = tokio::sync::oneshot::channel();
    let at_java_stage = AtomicBool::new(false);
    let observe = |stage| {
        at_java_stage.store(
            matches!(
                stage,
                LaunchStage::SelectingJava | LaunchStage::DownloadingJava
            ),
            Ordering::Relaxed,
        );
        let _ = send.send(Event::Stage(stage));
    };
    let mut request = LaunchRequest::for_instance(intent.instance.clone());
    request.java = intent.once.java.clone();
    request.memory_mb = intent.once.memory;
    request.account_id = intent.account.clone();
    request.attempt_id = Some(intent.attempt.clone());
    request.launcher_size = Some(intent.size);
    request.resume_missing_java = intent.resume_missing_java;
    let mut check: Option<ylmcl_app::BeforeGameSpawn> = None;
    if let Some(target) = &intent.join {
        let _ = send.send(Event::Launch("正在核对本机服务器与客户端…".into()));
        request.local_server_port = Some(
            target
                .resolve(service.clone(), intent.instance.clone())
                .await?,
        );
        let target = target.clone();
        let app = service.clone();
        let client = intent.instance.clone();
        check = Some(Box::new(move || target.recheck(&app, &client)));
    }
    let download = matches!(mode, Mode::Download);
    let force = if let Mode::Force(p) = &mode {
        Some(p.clone())
    } else {
        None
    };
    let report = match service
        .launch_desktop_session_checked(
            request,
            download,
            force,
            ylmcl_app::DesktopSessionControl {
                finished: settled,
                exit: Some(exit_rx),
                capture_console: !cfg!(windows) || policy != LaunchWindow::ExitWhenReady,
            },
            check,
            &observe,
        )
        .await
    {
        Ok(r) => r,
        Err(e)
            if e.code == ylmcl_contract::ErrorCode::JavaNotFound
                || (!matches!(mode, Mode::Check) && at_java_stage.load(Ordering::Relaxed)) =>
        {
            let (inventory, status) = tokio::try_join!(
                service.java_inventory(false),
                service.instance_java_statuses(Some(intent.instance.clone()))
            )
            .map_err(|e| e.message)?;
            return Ok(Finish::Missing(Box::new(launch_java::Missing {
                intent,
                may_resume_attempt: e.code == ylmcl_contract::ErrorCode::JavaNotFound,
                message: e.message,
                status: status.into_iter().next(),
                runtimes: inventory
                    .runtimes
                    .into_iter()
                    .filter(|r| r.available && r.architecture.is_some() && !r.early_access)
                    .collect(),
            })));
        }
        Err(e) => {
            return Ok(Finish::Problem(Box::new(
                launch_feedback::Problem::reported(intent.instance, e),
            )));
        }
    };
    if report.state != LaunchState::ProcessStarted {
        return launch_feedback::settled(finished.await, true);
    }
    let _ = send.send(Event::SessionStarted(intent.instance.clone()));
    let observed = |stage| {
        if let (Some(id), Some(session)) = (&report.instance_id, &report.session_id)
            && let Err(e) = service.record_window_observation(id, session, stage)
        {
            ylmcl_storage::diagnostic!("could not record window observation: {}", e.message);
        }
        observe(stage);
    };
    #[cfg(windows)]
    {
        observed(LaunchStage::WaitingForWindow);
        let mut consecutive = 0;
        let started = std::time::Instant::now();
        let mut slow = false;
        let mut displayed = 0;
        loop {
            tokio::select! {biased;
                ended = &mut finished => {
                    observed(LaunchStage::ExitedBeforeWindow);
                    return launch_feedback::settled(ended, true);
                },
                _=tokio::time::sleep(Duration::from_millis(if consecutive > 0 {250} else if slow {1000} else {150}))=>{
                    if ylmcl_desktop_host::game_window_visible(report.pid){consecutive+=1}else{consecutive=0}
                    if consecutive>=2{break}
                    let seconds = started.elapsed().as_secs();
                    if !slow && seconds >= 20 {
                        slow = true;
                        observed(LaunchStage::WindowSlow);
                    }
                    if seconds != displayed {
                        displayed = seconds;
                        let _ = send.send(Event::Waiting(seconds));
                    }
                }
            }
        }
        observed(LaunchStage::WindowReady);
        player::selection::remember_opened(
            &service,
            &intent.instance,
            report.instance_id.as_deref(),
            LaunchStage::WindowReady,
            send,
        )
        .await;
        if policy != LaunchWindow::KeepOpen {
            if notice_started.is_none() && service.background_work_is_running() {
                let _ = send.send(Event::BackgroundWorkContinues);
                notice_started = Some(std::time::Instant::now());
            }
            if let Some(started) = notice_started {
                let remaining = Duration::from_millis(1400).saturating_sub(started.elapsed());
                tokio::select! { biased;
                    result = &mut finished => {
                        return launch_feedback::settled(result, false);
                    }
                    _ = tokio::time::sleep(remaining) => {}
                }
            }
            let (park, parked) = tokio::sync::oneshot::channel();
            let (reopen, reopened) = tokio::sync::oneshot::channel();
            let parked = if send.send(Event::Visible(report.pid, park, reopen)).is_ok() {
                parked.await.unwrap_or(false)
            } else {
                false
            };
            if parked {
                return finish_parked_game(&service, policy, finished, exit_tx, reopened).await;
            }
        }
    }
    #[cfg(not(windows))]
    {
        observed(LaunchStage::WindowDetectionUnavailable);
    }
    launch_feedback::settled(finished.await, false)
}

#[cfg(windows)]
async fn finish_parked_game(
    service: &AppService,
    policy: LaunchWindow,
    mut finished: tokio::sync::oneshot::Receiver<ylmcl_contract::SessionReport>,
    exit: tokio::sync::oneshot::Sender<ylmcl_app::SessionExit>,
    mut reopened: tokio::sync::oneshot::Receiver<()>,
) -> Result<launch_java::Finish, String> {
    use launch_java::Finish;

    let restore = policy == LaunchWindow::RestoreAfterGame;
    let idle = service.wait_for_idle_exit();
    tokio::pin!(idle);
    let permit = tokio::select! { biased;
        result = &mut finished => {
            let end = launch_feedback::settled(result, false)?;
            if restore || matches!(end,Finish::Problem(_)) { return Ok(end); }
            let permit = tokio::select! {
                biased;
                Ok(()) = &mut reopened => return Ok(end),
                permit = &mut idle => permit.map_err(|error| error.message)?,
            };
            permit.commit();
            return Ok(Finish::Quit);
        }
        Ok(()) = &mut reopened => {
            return launch_feedback::settled(finished.await, false);
        }
        permit = &mut idle => permit.map_err(|error| error.message)?,
    };
    drop(reopened);
    let (reply, result) = tokio::sync::oneshot::channel();
    let adopted = if exit.send(ylmcl_app::SessionExit { restore, reply }).is_ok() {
        result
            .await
            .ok()
            .transpose()
            .map_err(|error| error.message)?
            .unwrap_or(false)
    } else {
        false
    };
    if adopted {
        permit.commit();
        return Ok(Finish::Quit);
    }
    // A game that exits before the supervisor commits belongs to the old
    // monitor. Keep the live view, not a second copy of the whole application.
    if !restore {
        let end = launch_feedback::settled(finished.await, false)?;
        if matches!(end, Finish::Problem(_)) {
            return Ok(end);
        }
        permit.commit();
        return Ok(Finish::Quit);
    }
    drop(permit);
    launch_feedback::settled(finished.await, false)
}

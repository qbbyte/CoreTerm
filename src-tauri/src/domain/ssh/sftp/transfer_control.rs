//! 传输任务的控制面：取消、暂停、并发槽与全局限速。
//!
//! 与具体的上传 / 下载循环分开：这里只维护标志、通知和速率时间线，
//! 传输循环在每个分块边界调用 `checkpoint` / `throttle` 即可。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};

use crate::error::AppResult;
use crate::events::{EventSink, TransferProgress};

/// 用户主动取消时统一的错误文案；`report` 据此区分“已取消”与真正的失败。
pub(super) const CANCELED_ERR: &str = "已取消";

/// 单个传输任务的控制块：取消与暂停都靠原子标志，`Notify` 用来叫醒
/// 正阻塞在暂停等待里的任务（恢复、取消都必须唤醒，否则暂停中的任务退不出去）。
pub(super) struct TransferControl {
    cancel: AtomicBool,
    paused: AtomicBool,
    notify: Notify,
    /// 整目录重试 / 恢复时是否跳过已完整落盘的文件
    pub(super) skip_completed: bool,
    /// 每个文件提交后是否做 SHA-256 校验（显式开启，大文件会多读一遍）
    pub(super) verify_sha256: bool,
    /// 目录增量合并：远端已存在且不旧于本地的文件跳过
    pub(super) sync_newer: bool,
    /// 同一连接共享的并发槽：限制同时写入的大文件数，避免挤占终端与目录浏览
    slots: Arc<Semaphore>,
    /// 当前任务占着的槽位；暂停时主动释放，恢复后再抢回来
    slot: tokio::sync::Mutex<Option<OwnedSemaphorePermit>>,
    /// 该任务独立限速（字节/秒），0 表示跟随全局限速
    task_limit: AtomicU64,
    task_next_free: Mutex<Option<Instant>>,
}

impl TransferControl {
    fn new(
        slots: Arc<Semaphore>,
        skip_completed: bool,
        verify_sha256: bool,
        sync_newer: bool,
    ) -> Self {
        Self {
            cancel: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            notify: Notify::new(),
            skip_completed,
            verify_sha256,
            sync_newer,
            slots,
            slot: tokio::sync::Mutex::new(None),
            task_limit: AtomicU64::new(0),
            task_next_free: Mutex::new(None),
        }
    }

    async fn release_slot(&self) {
        self.slot.lock().await.take();
    }
}

fn transfers() -> &'static Mutex<HashMap<String, Arc<TransferControl>>> {
    static T: OnceLock<Mutex<HashMap<String, Arc<TransferControl>>>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 每条 SSH 连接独立的传输并发信号量（默认最多同时跑 3 个任务）。
fn transfer_slots(session_id: &str) -> Arc<Semaphore> {
    static S: OnceLock<Mutex<HashMap<String, Arc<Semaphore>>>> = OnceLock::new();
    let map = S.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard
        .entry(session_id.to_string())
        .or_insert_with(|| Arc::new(Semaphore::new(crate::config::TRANSFER_CONCURRENCY)))
        .clone()
}

/// 全局限速器：所有传输任务共享同一条时间线，保证是总带宽上限而不是每个任务各限一份。
/// 0 表示不限速。等待时按 50 ms 切片，取消 / 暂停都能及时响应。
struct RateLimiter {
    bytes_per_sec: AtomicU64,
    /// 下一块数据最早可以发出的时刻
    next_free: Mutex<Option<Instant>>,
}

fn limiter() -> &'static RateLimiter {
    static L: OnceLock<RateLimiter> = OnceLock::new();
    L.get_or_init(|| RateLimiter {
        bytes_per_sec: AtomicU64::new(0),
        next_free: Mutex::new(None),
    })
}

pub(crate) fn set_limit(bytes_per_sec: u64) {
    limiter()
        .bytes_per_sec
        .store(bytes_per_sec, Ordering::Relaxed);
    // 改限速后清掉旧速率下预约的时间片，否则放宽限速时还要白等旧预约
    if let Ok(mut next) = limiter().next_free.lock() {
        *next = None;
    }
}

/// 单独限制某个任务的速率（字节/秒）；0 表示取消任务限速、重新跟随全局。
pub(crate) fn set_task_limit(tid: &str, bytes_per_sec: u64) -> AppResult<()> {
    if let Ok(m) = transfers().lock() {
        if let Some(t) = m.get(tid) {
            t.task_limit.store(bytes_per_sec, Ordering::Relaxed);
            if let Ok(mut next) = t.task_next_free.lock() {
                *next = None;
            }
            return Ok(());
        }
    }
    Err("任务不存在".into())
}

/// 传输循环的检查点：处理取消；暂停时上报一次 `paused` 并阻塞等待恢复；
/// 运行时确保任务占有一个并发槽（排队等槽位时也能随时取消 / 暂停）。
///
/// 用 `notify_one` 而不是 `notify_waiters`：前者会留下一张"许可"，
/// 命令先到、任务后进入等待时也不会丢唤醒。
pub(super) async fn checkpoint(
    sink: &Arc<dyn EventSink>,
    ctrl: &TransferControl,
    prog: &mut TransferProgress,
) -> AppResult<()> {
    loop {
        if ctrl.cancel.load(Ordering::Relaxed) {
            ctrl.release_slot().await;
            return Err(CANCELED_ERR.into());
        }
        if ctrl.paused.load(Ordering::Relaxed) {
            if prog.status != "paused" {
                prog.status = "paused".into();
                sink.transfer(prog.clone());
            }
            // 暂停期间不占并发槽，别让暂停的任务把新任务堵在门外
            ctrl.release_slot().await;
            ctrl.notify.notified().await;
            continue;
        }
        if prog.status == "paused" {
            prog.status = "running".into();
            sink.transfer(prog.clone());
        }
        if ctrl.slot.lock().await.is_some() {
            return Ok(());
        }
        // 排队等槽位时也要能被取消 / 暂停唤醒：每 40ms 回到循环顶部重查标志
        let acquired = tokio::select! {
            permit = ctrl.slots.clone().acquire_owned() => permit.ok(),
            () = tokio::time::sleep(Duration::from_millis(40)) => None,
        };
        if let Some(permit) = acquired {
            *ctrl.slot.lock().await = Some(permit);
            return Ok(());
        }
    }
}

/// 按全局限速为本块数据预约发送时刻并等待到点；等待期间仍响应取消/暂停。
pub(super) async fn throttle(
    sink: &Arc<dyn EventSink>,
    ctrl: &TransferControl,
    prog: &mut TransferProgress,
    bytes: usize,
) -> AppResult<()> {
    let global_rate = limiter().bytes_per_sec.load(Ordering::Relaxed);
    let task_rate = ctrl.task_limit.load(Ordering::Relaxed);
    if bytes == 0 || (global_rate == 0 && task_rate == 0) {
        return Ok(());
    }
    let now = Instant::now();
    let reserve = |rate: u64, slot: &Mutex<Option<Instant>>| -> Option<Instant> {
        if rate == 0 {
            return None;
        }
        let mut next = slot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let start = match *next {
            Some(t) if t > now => t,
            _ => now,
        };
        let finish = start
            + Duration::from_nanos(
                u64::try_from(u128::from(bytes as u64) * 1_000_000_000 / u128::from(rate.max(1)))
                    .unwrap_or(u64::MAX),
            );
        *next = Some(finish);
        Some(finish)
    };
    let global_deadline = reserve(global_rate, &limiter().next_free);
    let task_deadline = reserve(task_rate, &ctrl.task_next_free);
    let Some(deadline) = global_deadline.max(task_deadline) else {
        return Ok(());
    };
    loop {
        if let Err(e) = checkpoint(sink, ctrl, prog).await {
            // 已取消的任务不保留预约的时间片，避免别的传输替它白等
            if global_deadline == Some(deadline) {
                let mut next = limiter()
                    .next_free
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if *next == Some(deadline) {
                    *next = None;
                }
            }
            if task_deadline == Some(deadline) {
                let mut next = ctrl
                    .task_next_free
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if *next == Some(deadline) {
                    *next = None;
                }
            }
            return Err(e);
        }
        let now = Instant::now();
        if now >= deadline {
            return Ok(());
        }
        tokio::time::sleep((deadline - now).min(Duration::from_millis(50))).await;
    }
}

pub(super) fn register(
    tid: &str,
    session_id: &str,
    skip_completed: bool,
    verify_sha256: bool,
    sync_newer: bool,
) -> Arc<TransferControl> {
    let ctrl = Arc::new(TransferControl::new(
        transfer_slots(session_id),
        skip_completed,
        verify_sha256,
        sync_newer,
    ));
    if let Ok(mut m) = transfers().lock() {
        m.insert(tid.to_string(), ctrl.clone());
    }
    ctrl
}

pub(super) fn finish(tid: &str) {
    if let Ok(mut m) = transfers().lock() {
        m.remove(tid);
    }
}

pub(crate) fn cancel(tid: &str) -> AppResult<()> {
    if let Ok(m) = transfers().lock() {
        if let Some(t) = m.get(tid) {
            t.cancel.store(true, Ordering::Relaxed);
            t.notify.notify_one();
            return Ok(());
        }
    }
    Err("任务不存在".into())
}

/// 暂停 / 恢复。只改标志并唤醒任务，状态事件由传输循环自己的检查点发出，
/// 避免命令层与收尾事件竞争最后一条进度。
pub(crate) fn set_paused(tid: &str, paused: bool) -> AppResult<()> {
    if let Ok(m) = transfers().lock() {
        if let Some(t) = m.get(tid) {
            t.paused.store(paused, Ordering::Relaxed);
            t.notify.notify_one();
            return Ok(());
        }
    }
    Err("任务不存在".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_limit_clears_reserved_schedule() {
        *limiter().next_free.lock().unwrap() = Some(Instant::now() + Duration::from_secs(30));
        set_limit(1024 * 1024);
        assert!(limiter().next_free.lock().unwrap().is_none());
        set_limit(0);
    }

    #[test]
    fn transfer_slots_are_shared_per_session() {
        let a = transfer_slots("test-session-slots");
        let b = transfer_slots("test-session-slots");
        assert!(Arc::ptr_eq(&a, &b));
        assert_eq!(a.available_permits(), crate::config::TRANSFER_CONCURRENCY);
    }
}

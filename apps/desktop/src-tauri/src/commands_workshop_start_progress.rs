use super::*;
use crate::commands::commands_install_progress::run_storage_task_with_progress;
use crate::commands::commands_runtime_prestart_update::PrestartConsole;
use app_core::{InstallVerificationProgress, InstallVerificationStage};

pub(super) struct Progress<'a> {
    lease: &'a InstallationJobLease,
    console: Option<PrestartConsole>,
    error: Option<String>,
}

impl<'a> Progress<'a> {
    pub(super) fn open(
        lease: &'a InstallationJobLease,
        storage: &StorageBootstrap,
        path: Option<&str>,
    ) -> Result<Self, String> {
        let console = path
            .map(|path| PrestartConsole::open_for_startup(path, storage))
            .transpose()
            .map_err(|error| format!("启动日志无法打开：{error}"))?;
        Ok(Self {
            lease,
            console,
            error: None,
        })
    }

    pub(super) fn update(&mut self, update: InstallProgressUpdate) {
        if self.error.is_some() {
            return;
        }
        let result = (|| {
            if let Some(console) = &mut self.console {
                console
                    .update(&update)
                    .map_err(|error| format!("启动日志写入失败：{error}"))?;
            }
            if !update.is_raw_output() {
                self.lease
                    .update(|job| apply_install_progress(job, &update))?;
            }
            Ok(())
        })();
        if let Err(error) = result {
            self.error = Some(error);
            self.lease.cancellation().cancel();
        }
    }

    pub(super) fn finish_section<T>(&mut self, result: Result<T, String>) -> Result<T, String> {
        if let Some(console) = &mut self.console
            && let Err(error) = console.flush_section()
        {
            self.error
                .get_or_insert_with(|| format!("启动日志收尾失败：{error}"));
            self.lease.cancellation().cancel();
        }
        match (result, self.error.take()) {
            (Err(error), Some(output)) => Err(format!("{error}\n{output}")),
            (result, None) => result,
            (Ok(_), Some(output)) => Err(output),
        }
    }

    pub(super) async fn blocking<T: Send + 'static>(
        &mut self,
        operation: &StorageContextOperationGuard,
        work: impl FnOnce(&mut dyn FnMut(InstallVerificationProgress)) -> T + Send + 'static,
    ) -> Result<T, tokio::task::JoinError> {
        run_storage_task_with_progress(operation, work, |value| {
            let detail = match value.stage {
                InstallVerificationStage::CheckingSourceData => "正在核对本地 Workshop 模组文件…",
                InstallVerificationStage::PreservingData => "正在备份 Workshop 模组缓存…",
                InstallVerificationStage::CheckingRecoveryData => "正在校验 Workshop 恢复副本…",
                InstallVerificationStage::RestoringData => "正在恢复 Workshop 模组缓存…",
                InstallVerificationStage::CheckingRestoredData => {
                    "正在校验恢复后的 Workshop 模组缓存…"
                }
                InstallVerificationStage::CleaningRecoveryData => "正在清理 Workshop 恢复副本…",
                _ => {
                    self.update(
                        crate::commands::commands_install_progress::verification_install_progress(
                            value,
                        ),
                    );
                    return;
                }
            };
            self.update(InstallProgressUpdate::verification(detail, value));
        })
        .await
    }

    pub(super) fn shard(&mut self, name: &str, value: InstallVerificationProgress) {
        let action = match value.stage {
            InstallVerificationStage::DeployingWorkshopData => "正在部署创意工坊模组",
            InstallVerificationStage::CheckingRecoveryData
            | InstallVerificationStage::CheckingRestoredData => "正在校验创意工坊模组文件",
            _ => "正在检查创意工坊模组缓存",
        };
        self.update(InstallProgressUpdate::verification(
            format!("{action}（{name}）…"),
            value,
        ));
    }
}

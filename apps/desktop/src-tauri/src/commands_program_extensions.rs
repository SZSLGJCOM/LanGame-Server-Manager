//! File preparation for a stopped, owned instance after its program update.
use super::*;
use app_storage::InstanceProgramMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ManagedExtensionSync {
    Prepared,
    UsingVerifiedFiles,
    Unavailable,
    OnNextStart,
    RequiresToolPreparation,
}

impl ManagedExtensionSync {
    pub(super) fn is_prepared(self) -> bool {
        matches!(self, Self::Prepared | Self::UsingVerifiedFiles)
    }

    pub(super) fn job_detail(self) -> &'static str {
        match self {
            Self::Prepared => "服务器程序已更新，已同步当前版本可用的配套插件文件。",
            Self::UsingVerifiedFiles => {
                "服务器程序已更新，继续使用已验证的本地兼容插件。此次未能从更新源确认最新版本。"
            }
            Self::Unavailable => "服务器程序已更新，当前缺少兼容的配套插件或加载器。",
            Self::OnNextStart => "共享服务器程序已更新；各实例将在下次启动时同步自己的配套插件。",
            Self::RequiresToolPreparation => {
                "服务器程序已更新，请在方舟生物工具中重新准备已安装的扩展。"
            }
        }
    }
}

#[derive(Debug, Serialize)]
pub struct InstanceProgramUpdateResult {
    #[serde(flatten)]
    pub program: ModuleInstallResult,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub managed_extensions: Option<ManagedExtensionSync>,
}

pub(super) async fn synchronize(
    storage: &StorageBootstrap,
    instance: &InstanceDetails,
    mode: InstanceProgramMode,
    operation: &StorageContextOperationGuard,
) -> Result<Option<ManagedExtensionSync>, String> {
    let module = instance.summary.module_id.as_str();
    if matches!(module, "arksurvivalevolved" | "arksurvivalascended") {
        if mode != InstanceProgramMode::Independent {
            return Ok(None);
        }
        return Ok(
            super::commands_ark_tools::check_owned_tools_after_update(instance)
                .await?
                .map(|ready| {
                    if ready {
                        ManagedExtensionSync::Prepared
                    } else {
                        ManagedExtensionSync::RequiresToolPreparation
                    }
                }),
        );
    }
    if !super::commands_save_startup::requires_private_program(module) {
        return Ok(None);
    }
    if mode != InstanceProgramMode::Independent {
        return Ok(Some(ManagedExtensionSync::OnNextStart));
    }
    super::commands_save_startup::cleanup_retired_files(instance, operation).await?;
    if module == "enshrouded" {
        return super::commands_enshrouded_control::synchronize_after_update(storage, instance)
            .await
            .map(Some);
    }
    let prepared = match module {
        "runescapedragonwilds" => {
            super::commands_dragonwilds_player_query::prepare(instance, operation, None).await?;
            super::commands_dragonwilds_player_control::prepare(instance, None).await?
        }
        "theforest" => super::commands_theforest_control::prepare(storage, instance).await?,
        "valheim" => {
            super::commands_valheim_control::ensure_installed(storage, instance, operation).await?
        }
        _ if crate::unreal_loader::supported(module) => {
            super::commands_save_startup::ensure_unreal_files(instance, operation).await?
        }
        _ => {
            super::commands_managed_save_control::ensure_installed(storage, instance, operation)
                .await?
        }
    };
    Ok(Some(if prepared {
        ManagedExtensionSync::Prepared
    } else {
        ManagedExtensionSync::Unavailable
    }))
}

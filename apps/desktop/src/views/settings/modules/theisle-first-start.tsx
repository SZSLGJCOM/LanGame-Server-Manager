import { useId } from "react";
import { useI18n } from "../../../i18n";
import { ConfigurationFieldResourceLink } from "../ConfigurationFieldResourceLink";

export function TheIsleFirstStart() {
  const { t } = useI18n();
  const id = useId();
  return <div className="configuration-workspace__notice" role="note" data-theisle-first-start>
    <span>{t("theisle.settings.eosSetup")}</span>
    <code>data/Engine.ini</code>
    <span>{t("theisle.settings.eosSource")}</span>
    <span>{t("theisle.settings.eosPrivacy")}</span>
    <ConfigurationFieldResourceLink id={`theisle-eos-${id}`}
      url="https://steamcommunity.com/app/376210/discussions/17/5315953514596839550/" t={t}>
      {t("theisle.settings.eosGuide")}
    </ConfigurationFieldResourceLink>
    <span>{t("theisle.settings.firstStart")}</span>
  </div>;
}

using System;
using LanGame.SaveControl;

namespace LanGame.CoreKeeper
{
    public sealed class SaveControl : PugMod.IMod
    {
        private SaveLoop control;
        private CoreSaveTarget active;
        private string entitiesHash, componentsHash;
        private Type serializationGroupType;
        public void EarlyInit() { }
        public void Init()
        {
            string root = Environment.GetEnvironmentVariable("LGSM_COREKEEPER_SAVE_ROOT");
            if (String.IsNullOrEmpty(root)) return;
            Type manager = NativeBinding.Type("Pug.Other", "Manager");
            string sdkHash;
            string groupAssembly = "Pug.Other";
            string groupHash = null;
            string primary = NativeBinding.FileDigest(manager.Assembly.Location);
            switch (primary)
            {
                case "631b58cfb806e838bc0c770963b3ec13edeba368007e2ad91e280bd7bf8ad2b0":
                case "74836f1660d8e3dd9f7893fecf7a10827dff7c92a73d76139ff6cb5c93544c23":
                    entitiesHash = "e4f03d5dcc4547f2730218fd128e918a26d24590f31b827d334c09a0de2e762a";
                    componentsHash = "c2822ba48eec76430167963ddfd885eb2d5225cf5193850f1833583a27401d0f";
                    sdkHash = "ed2157a69174d6e85331d2744e3e3c9c43fa7e1e69be344aac1158c3f711ec5d";
                    break;
                case "042b6db4b62a34c5354b19e478302b723b3c89a4e6c6912ffd0ce91c78311938":
                    entitiesHash = "d73687d44b81ceccb1f0416cd373d75e2dc58d8d998ed26310e31f48650a6c1d";
                    componentsHash = "564660969f1c3630fbe6e133e118ced32906682bc8b53839a139211cc4fd177f";
                    sdkHash = "6f1bd3ea3c46c7e6392c42f27bca6baf1bfb13a4eaa89756941eb51e193e7664";
                    break;
                case "255071580fed4d6ff31c713a6b6e57e3ee4da4f39b0aedea30ba75af719ccf70":
                case "b687127873be72230e586dcdd0822950b6eab0471d4e55c263d0c09ef1cba713":
                    entitiesHash = "bcd59ce2bc10f1269fcbabe8787e1a50dc7ad55b32def09e2a36710433921698";
                    componentsHash = "de19cd1a4e2ca3e3b1de6fced68d7293a0b6ab992899202bbe1d587b5f2b8554";
                    sdkHash = "9bfd90a44be0deee7611447d956a4a20c2d788f9cd5415240198efbf7898dbc1";
                    groupAssembly = "Pug.ECS.SystemGroups";
                    groupHash = "3bb28694146109d84eedda2c2304e48bf34cad8c03f252dead8ef1ea50a5582f";
                    break;
                case "3345ee780cf91988cf189d57e2f9efb98c1aba5a70c3a9d0d23793ce27fde709":
                    entitiesHash = "81d2778e6a89cbbe033c56a2dd89a2d96331729e59491a862b43be028ef00d6d";
                    componentsHash = "546a070f9bbe87c4749a06d6c17dfd91f97fa45412228f8bc6ee1aaff1901eaa";
                    sdkHash = "149fbe2991ea37912a15e256953c14a0d9065515afa7f18d27c77ee9df39aaa8";
                    groupAssembly = "Pug.ECS.SystemGroups";
                    groupHash = "85d56b8bb091b8b3cb7e84d17972207903751eebd945da0dc220f0b675a1009f";
                    break;
                case "00ab56b820184a6641c520da101c94f10d0d397ac3ab06681758c926dab69df0":
                    entitiesHash = "58d855449c256c961ba6d775a213873fd9fe873bd8b9a958c0d9b8bd98bb6c52";
                    componentsHash = "b5709f76a05a7f2957b361e3f27d8ee619811b4a6598e017140cb53917f57c8a";
                    sdkHash = "fda91b9bceee1f9981c899e82cbff8d14e8e74e22cc2d5f4451c306ff5a2518b";
                    groupAssembly = "Pug.ECS.SystemGroups";
                    groupHash = "eeaa096a6037b814e571fff68c6665bed24cf58dfb45b1a4d208445fc1eadbc3";
                    break;
                default:
                    throw new SaveFailure("unsupported_native_build");
            }
            NativeBinding.VerifyFile(typeof(PugMod.IMod).Assembly.Location, sdkHash);
            serializationGroupType = NativeBinding.Type(groupAssembly, "SerializationSystemGroup");
            NativeBinding.VerifyFile(serializationGroupType.Assembly.Location, groupHash ?? primary);
            control = new SaveLoop(root, "corekeeper", new SaveAdapter(Prepare, Observe, Abandon));
        }
        private Func<SaveReceipt> Prepare()
        {
            CoreSaveTarget target = new CoreSaveTarget(entitiesHash, componentsHash, serializationGroupType);
            return delegate {
                if (!target.Submit()) return SaveReceipt.Rejected;
                active = target;
                return SaveReceipt.Pending;
            };
        }
        private SaveReceipt Observe()
        {
            if (active == null) throw new SaveFailure("native_outcome_unknown");
            return active.Advance() ? SaveReceipt.Dispatched : SaveReceipt.Pending;
        }
        private void Abandon() { active = null; }
        public void Update()
        {
            if (control == null) return;
            try { control.Update(); }
            catch
            {
                UnityEngine.Debug.LogError("LanGame save control disabled: invalid IPC state.");
                Shutdown();
            }
        }
        public void Shutdown()
        {
            try { if (control != null) control.Dispose(); }
            finally { control = null; active = null; }
        }
        public void ModObjectLoaded(UnityEngine.Object value) { }
        public bool CanBeUnloaded() { return control == null; }
    }
}

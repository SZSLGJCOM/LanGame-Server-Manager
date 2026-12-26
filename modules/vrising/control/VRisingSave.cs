using System;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Reflection;
using BepInEx;
using BepInEx.Unity.IL2CPP;
using HarmonyLib;
using LanGame.SaveControl;

namespace LanGame.VRising
{
    [BepInPlugin("local.langame.vrising.save", "LanGame Save Control", "0.1.0")]
    public sealed class SaveControl : BasePlugin
    {
        private static SaveControl current;
        private SaveLoop control;
        private static object bootstrap;
        private HarmonyLib.Harmony updateHook;
        public override void Load()
        {
            string root = Environment.GetEnvironmentVariable("LGSM_VRISING_SAVE_ROOT");
            if (String.IsNullOrEmpty(root)) return;
            string image = Process.GetCurrentProcess().MainModule.FileName;
            if (!String.Equals(Path.GetFileName(image), "VRisingServer.exe", StringComparison.OrdinalIgnoreCase))
                throw new SaveFailure("wrong_host");
            string game = Path.GetDirectoryName(image);
            string metadata;
            switch (NativeBinding.FileDigest(Path.Combine(game, "GameAssembly.dll")))
            {
                case "ff366577fb0c707c42b8bde242304653aaa37f6ff0665ab9520150ceb692aed1":
                    metadata = "58d3cea9b9b546ad3d734ba2a7296ac3c9820491eec7bb108a03cfbcb1065f85";
                    break;
                case "443d2a5cfd072d852cf9157d17a85532ee47449f67bd588026fe594336b51e0e":
                    metadata = "e6bd49cd7860fea4478b25e84d3574f357c92271a198b901863031e1e3eeee0e";
                    break;
                default:
                    throw new SaveFailure("unsupported_native_build");
            }
            NativeBinding.VerifyFile(Path.Combine(game, "VRisingServer_Data/il2cpp_data/Metadata/global-metadata.dat"), metadata);
            Type type = NativeBinding.Type("ProjectM", "ProjectM.ServerBootstrapSystem");
            MethodInfo update = NativeBinding.Method(type, "OnUpdate", BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.Instance, typeof(void));
            try
            {
                control = new SaveLoop(root, "vrising", new SaveAdapter(Prepare));
                current = this;
                updateHook = new HarmonyLib.Harmony("local.langame.vrising.save");
                updateHook.Patch(update,
                    postfix: new HarmonyMethod(typeof(SaveControl).GetMethod("AfterUpdate", BindingFlags.NonPublic | BindingFlags.Static)));
            }
            catch { if (control != null) control.Dispose(); if (updateHook != null) updateHook.UnpatchSelf(); current = null; throw; }
        }
        private static void AfterUpdate(object __instance)
        {
            if (current == null || current.control == null) return;
            bootstrap = __instance;
            try { current.control.Update(); }
            catch
            {
                current.Log.LogError("LanGame save control disabled: invalid IPC state.");
                current.control.Dispose(); current.control = null;
            }
            finally { bootstrap = null; }
        }
        private static Func<SaveReceipt> Prepare()
        {
            object server = bootstrap;
            Type type = NativeBinding.Type("ProjectM", "ProjectM.ServerBootstrapSystem");
            if (server == null || server.GetType() != type) throw new SaveFailure("world_not_ready");
            PropertyInfo initialized = type.GetProperty("ServerIsInitialized", BindingFlags.Public | BindingFlags.Instance);
            PropertyInfo worldProperty = type.GetProperty("World", BindingFlags.Public | BindingFlags.Instance);
            if (initialized == null || initialized.PropertyType != typeof(bool) || worldProperty == null ||
                !(bool)initialized.GetValue(server, null)) throw new SaveFailure("world_not_ready");
            object world = worldProperty.GetValue(server, null);
            if (world == null) throw new SaveFailure("world_not_ready");
            PropertyInfo worldCreated = world.GetType().GetProperty("IsCreated", BindingFlags.Public | BindingFlags.Instance);
            PropertyInfo worldSequence = world.GetType().GetProperty("SequenceNumber", BindingFlags.Public | BindingFlags.Instance);
            if (worldCreated == null || worldCreated.PropertyType != typeof(bool) ||
                worldSequence == null || worldSequence.PropertyType != typeof(ulong) || !(bool)worldCreated.GetValue(world, null))
                throw new SaveFailure("world_not_ready");
            ulong sequence = (ulong)worldSequence.GetValue(world, null);
            Type runtimeType = NativeBinding.Type("ProjectM.Shared", "ProjectM.ServerRuntimeSettings");
            MethodInfo settingsMethod = NativeBinding.Method(type, "GetServerRuntimeSettings", BindingFlags.Public | BindingFlags.Instance, runtimeType);
            object settings = settingsMethod.Invoke(server, null);
            Type saveType = NativeBinding.Type("ProjectM", "ProjectM.TriggerPersistenceSaveSystem");
            MethodInfo getSystem = null;
            foreach (MethodInfo method in world.GetType().GetMethods(BindingFlags.Public | BindingFlags.Instance))
                if (method.Name == "GetExistingSystemManaged" && method.IsGenericMethodDefinition &&
                    method.GetGenericArguments().Length == 1 && method.GetParameters().Length == 0)
                { if (getSystem != null) throw new SaveFailure("api_unavailable"); getSystem = method; }
            if (getSystem == null) throw new SaveFailure("api_unavailable");
            object saves = getSystem.MakeGenericMethod(saveType).Invoke(world, null);
            if (saves == null) throw new SaveFailure("world_not_ready");
            Type serializerType = NativeBinding.Type("ProjectM", "ProjectM.SerializePersistenceSystemV2");
            object serializer = getSystem.MakeGenericMethod(serializerType).Invoke(world, null);
            if (serializer == null) throw new SaveFailure("world_not_ready");
            PropertyInfo saving = serializerType.GetProperty("IsSaving", BindingFlags.Public | BindingFlags.Instance);
            if (saving == null || saving.PropertyType != typeof(bool) || (bool)saving.GetValue(serializer, null))
                throw new SaveFailure("save_busy");
            MethodInfo ready = NativeBinding.Method(saveType, "IsReadyToSave", BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance, typeof(bool), runtimeType);
            if (!(bool)ready.Invoke(saves, new[] { settings })) throw new SaveFailure("save_busy");
            MethodInfo save = NativeBinding.Method(saveType, "TriggerAutoSave", BindingFlags.Public | BindingFlags.Instance, typeof(bool), runtimeType);
            ObserveNativeSaveTiming(settings);
            IntPtr worldPointer = Pointer(world);
            return delegate {
                object activeWorld = worldProperty.GetValue(server, null);
                if (Pointer(server) != Pointer(bootstrap) || !(bool)initialized.GetValue(server, null) ||
                    Pointer(activeWorld) != worldPointer || !(bool)worldCreated.GetValue(activeWorld, null) ||
                    (ulong)worldSequence.GetValue(activeWorld, null) != sequence)
                    throw new SaveFailure("target_changed");
                // Native bool acceptance queues its normal autosave; it is not
                // a completed-write receipt. SaveLoop never repeats this call.
                return (bool)save.Invoke(saves, new[] { settings }) ? SaveReceipt.Dispatched : SaveReceipt.Rejected;
            };
        }
        private static bool ObserveNativeSaveTiming(object settings)
        {
            if (Environment.GetEnvironmentVariable("LANGAME_NATIVE_EXACT_SAVE_READBACK") != "true" ||
                Environment.GetEnvironmentVariable("LANGAME_NATIVE_MANUAL_SAVE") != "true" ||
                Environment.GetEnvironmentVariable("LANGAME_NATIVE_MANUAL_SAVE_RESTART") != "true") return false;
            try
            {
                FieldInfo interval = settings.GetType().GetField("AutoSaveIntervalSeconds", BindingFlags.Public | BindingFlags.Instance);
                FieldInfo variance = settings.GetType().GetField("AutoSaveIntervalVarianceSeconds", BindingFlags.Public | BindingFlags.Instance);
                if (interval == null || variance == null || interval.FieldType != typeof(float) || variance.FieldType != typeof(float))
                    return false;
                Console.WriteLine("LANGAME_NATIVE_SAVE_TIMING interval_seconds=" +
                    ((float)interval.GetValue(settings)).ToString("R", CultureInfo.InvariantCulture) + " variance_seconds=" +
                    ((float)variance.GetValue(settings)).ToString("R", CultureInfo.InvariantCulture));
                return true;
            }
            catch (Exception)
            {
                // Missing diagnostic evidence fails isolated acceptance, never
                // the real save. This path does not change native settings.
                return false;
            }
        }
        private static IntPtr Pointer(object native)
        {
            if (native == null) throw new SaveFailure("world_not_ready");
            PropertyInfo property = native.GetType().GetProperty("Pointer", BindingFlags.Public | BindingFlags.Instance);
            if (property == null || property.PropertyType != typeof(IntPtr)) throw new SaveFailure("api_unavailable");
            IntPtr pointer = (IntPtr)property.GetValue(native, null);
            if (pointer == IntPtr.Zero) throw new SaveFailure("world_not_ready");
            return pointer;
        }
        public override bool Unload()
        {
            if (control != null) control.Dispose(); control = null;
            if (updateHook != null) updateHook.UnpatchSelf(); updateHook = null;
            current = null; bootstrap = null;
            return true;
        }
    }
}

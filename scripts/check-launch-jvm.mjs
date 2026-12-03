// Run the ignored real-JVM test explicitly. libtest otherwise exits successfully
// for an obsolete filter that selects zero tests.
import { spawnSync } from "node:child_process";

const selected = "pack_launch_matrix::all_distribution_adapters_start_a_real_jvm";
const jdk = process.env.YLMCL_COMPAT_JDK || process.env.JAVA_HOME_17_X64 || process.env.JAVA_HOME;
if (!jdk) throw Error("Set YLMCL_COMPAT_JDK to a JDK 17 for the launch compatibility check.");
const result = spawnSync("cargo", [
  "test", "--locked", "-p", "ylmcl-app", "--test", "app_service", selected,
  "--", "--ignored", "--exact", "--nocapture",
], { env: { ...process.env, YLMCL_COMPAT_JDK: jdk }, encoding: "utf8", stdio: ["ignore","pipe","inherit"] });
if (result.error) throw result.error;
process.stdout.write(result.stdout ?? "");
if (result.status !== 0 || !result.stdout?.includes("test result: ok. 1 passed;")) {
  process.exitCode = result.status || 1;
}

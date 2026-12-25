# Only with -PtestRelease=true (CI). The shipped release build does not use this.
# The instrumented test calls into the app and into libraries it shares with the app,
# which R8 would otherwise strip or rename. app.tether.phone.core is left to
# proguard-rules.pro on purpose: that is the rule the test is there to check.
-dontobfuscate
-keep class !app.tether.phone.core.**,app.tether.phone.** { *; }
-keep class kotlin.** { *; }
-keep class kotlinx.** { *; }
-keep class androidx.** { *; }

// A throwaway test app, not part of Tether: can an accessibility service notice copies
// on this phone? It asks for no permission, not even the internet, so it can send nothing.
plugins {
    alias(libs.plugins.android.application)
}

android {
    namespace = "app.tether.copyprobe"
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }
    buildToolsVersion = "37.0.0"

    defaultConfig {
        applicationId = "app.tether.copyprobe"
        minSdk = 33
        targetSdk = 37
        versionCode = 1
        versionName = "1"
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    testImplementation(libs.junit)
}

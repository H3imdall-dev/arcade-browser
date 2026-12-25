import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// The key the app is signed with (android/keys, kept off any repository): the same one each time, or phones refuse updates.
// The version: the engine's own (src-tauri/Cargo.toml), so the phone and the computers say the same and updates compare.
val engineVersion = rootProject.file("../src-tauri/Cargo.toml").readLines().first { it.startsWith("version = ") }.substringAfter('"').substringBefore('"')
val versionParts = engineVersion.split(".").map { it.toInt() }

val keys = Properties().apply { rootProject.file("keys/signing.properties").takeIf { it.exists() }?.inputStream()?.use { load(it) } }

android {
    namespace = "com.arcade.browser"
    compileSdk = 35
    // (Built outside the project folder, on the drive with room.)
    layout.buildDirectory = file((System.getenv("ARCADE_ANDROID") ?: "D:/arcade-android") + "/app-build")
    defaultConfig {
        applicationId = "com.arcade.browser"
        minSdk = 26
        targetSdk = 35
        // (0.1.40 -> 1041: always above the 40 of 0.1.39, and higher for each later version.)
        versionCode = versionParts[0] * 1_000_000 + versionParts[1] * 1_000 + versionParts[2] + 1
        versionName = engineVersion
        ndk { abiFilters += if (project.hasProperty("emu")) "x86_64" else "arm64-v8a" }
    }
    signingConfigs {
        create("ours") {
            if (keys.isNotEmpty()) {
                storeFile = rootProject.file("keys/arcade-browser.jks")
                storePassword = keys.getProperty("password")
                keyAlias = "arcade-browser"
                keyPassword = keys.getProperty("password")
            }
        }
    }
    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName("ours")
        }
    }
    // The frame: the desktop browser's own files, and the phone's.
    sourceSets["main"].assets.srcDirs("../../ui", "../phone-ui", "../../src-tauri/web3")
    compileOptions { sourceCompatibility = JavaVersion.VERSION_17; targetCompatibility = JavaVersion.VERSION_17 }
    kotlinOptions { jvmTarget = "17" }
    packaging { jniLibs { useLegacyPackaging = true } }
    buildFeatures { buildConfig = true }
    lint { checkReleaseBuilds = false }
}

dependencies {
    implementation("androidx.core:core:1.13.1")
    implementation("androidx.webkit:webkit:1.12.1")
}

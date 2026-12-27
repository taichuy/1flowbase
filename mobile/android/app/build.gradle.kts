buildscript {
    dependencies {
        classpath("org.jetbrains.kotlin:kotlin-gradle-plugin:2.4.21")
    }
}
plugins {
    id("com.android.application") version "9.1.1"
}
val productVersion = rootProject.file("../../VERSION").readText().trim()
val (major, minor, patch) = productVersion.split('.').map(String::toInt)
require(minor in 0..999 && patch in 0..999)
val productCode = major.toLong() * 1_000_000 + minor * 1_000L + patch
require(productCode in 1..2_100_000_000L)

android {
    namespace = "com.flowbase.mobile"
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }
    defaultConfig {
        applicationId = "com.flowbase.mobile"
        minSdk = 29
        targetSdk = 35
        versionCode = productCode.toInt()
        versionName = productVersion
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildTypes {
        debug { applicationIdSuffix = ".preview" }
    }
    splits {
        abi {
            isEnable = true
            reset()
            include("arm64-v8a", "x86_64")
            isUniversalApk = false
        }
    }
    packaging.jniLibs.useLegacyPackaging = true
}
dependencies {
    implementation("org.mozilla.geckoview:geckoview:162.0.20261218144139")
}

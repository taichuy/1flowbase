plugins {
    id("com.android.application") version "8.9.2"
    id("org.jetbrains.kotlin.android") version "2.1.20"
}
android {
    namespace = "com.flowbase.mobile"
    compileSdk = 35
    defaultConfig {
        applicationId = "com.flowbase.mobile"
        minSdk = 29
        targetSdk = 35
        versionCode = 3
        versionName = "0.3.0-preview"
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildTypes { debug { applicationIdSuffix = ".preview" } }
}
kotlin { compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) } }

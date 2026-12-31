plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// Never silently assemble a Kotlin-only browser when the Rust JNI build fails.
val rustJniDir = layout.buildDirectory.dir("generated/literust/jniLibs")
val buildRustJni by tasks.registering(Exec::class) {
    group = "build"
    workingDir(rootProject.projectDir)
    commandLine("bash", "ci/ndk-build.sh", rustJniDir.get().asFile.absolutePath)
    // Cargo tracks Rust modules, generated resources and the locked dependencies.
    // Always enter Cargo, including after a toolchain/SDK change.
    outputs.dir(rustJniDir)
    outputs.upToDateWhen { false }
}
android {
    namespace = "com.literust.browser"
    compileSdk = 35
    buildToolsVersion = "35.0.0"
    ndkVersion = "27.0.12077973"

    defaultConfig {
        applicationId = "com.literust.browser"
        minSdk = 24
        targetSdk = 35
        versionCode = 230001
        versionName = "0.23.0-android.alpha.1"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }
    sourceSets.getByName("main").jniLibs.srcDir(rustJniDir)
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    packaging {
        jniLibs {
            useLegacyPackaging = false
            // Cargo's release profile strips the library once. Package exactly
            // those verified bytes; never alter the JNI artifact in a second pass.
            keepDebugSymbols += "**/libliterust_android_core.so"
        }
    }
}

kotlin { compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) } }
tasks.named("preBuild").configure { dependsOn(buildRustJni) }

dependencies {
    androidTestImplementation("androidx.test:runner:1.6.2")
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
    androidTestImplementation("junit:junit:4.13.2")
}

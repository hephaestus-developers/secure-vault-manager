plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

val workspace: File = rootDir.parentFile
val minApi = 26

// One version for every program: the workspace's `YEAR.MONTH.PATCH`.
val appVersion = providers.fileContents(rootProject.layout.projectDirectory.file("../Cargo.toml"))
    .asText.map { Regex("""(?m)^version = "(.+)"$""").find(it)!!.groupValues[1] }

fun versionCodeOf(version: String): Int {
    val (year, month, patch) = version.split('.').map(String::toInt)
    return (year - 2000) * 100_000 + month * 1_000 + patch
}

// `-Psvm.abis=x86_64` builds for one processor only, which is quicker while developing.
val abis = providers.gradleProperty("svm.abis").orElse("arm64-v8a,armeabi-v7a,x86_64").get().split(',')

android {
    namespace = "io.github.hephaestus.svm"
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }
    ndkVersion = "30.0.16138531"

    defaultConfig {
        applicationId = "io.github.hephaestus.svm"
        minSdk = minApi
        targetSdk = 36
        versionName = appVersion.get()
        versionCode = versionCodeOf(appVersion.get())
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk { abiFilters += abis }
    }

    signingConfigs {
        // The key stays out of the repository; see android/README.md.
        System.getenv("SVM_KEYSTORE")?.let { path ->
            create("release") {
                storeFile = file(path)
                storePassword = System.getenv("SVM_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("SVM_KEY_ALIAS")
                keyPassword = System.getenv("SVM_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs.findByName("release")
        }
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

/** Builds `svm-mobile` for one processor and puts it where the APK takes it from. */
abstract class CargoBuild @Inject constructor(private val exec: ExecOperations) : DefaultTask() {
    @get:Internal abstract val repo: DirectoryProperty
    @get:Input abstract val abi: Property<String>
    @get:Input abstract val minApi: Property<Int>
    @get:Internal abstract val ndk: DirectoryProperty
    @get:OutputDirectory abstract val output: DirectoryProperty

    init {
        // Cargo knows best what changed.
        outputs.upToDateWhen { false }
    }

    @TaskAction
    fun build() {
        val (target, clang) = when (val name = abi.get()) {
            "arm64-v8a" -> "aarch64-linux-android" to "aarch64-linux-android"
            "armeabi-v7a" -> "armv7-linux-androideabi" to "armv7a-linux-androideabi"
            "x86_64" -> "x86_64-linux-android" to "x86_64-linux-android"
            else -> error("Unknown processor: $name")
        }
        val host = ndk.get().asFile.resolve("toolchains/llvm/prebuilt").listFiles()!!.first()
        val windows = System.getProperty("os.name").startsWith("Windows")
        val compiler = host.resolve("bin/$clang${minApi.get()}-clang${if (windows) ".cmd" else ""}").path
        val variable = target.replace('-', '_')
        exec.exec {
            workingDir = repo.get().asFile
            environment("CC_$variable", compiler)
            environment("AR_$variable", host.resolve("bin/llvm-ar${if (windows) ".exe" else ""}").path)
            environment("CARGO_TARGET_${variable.uppercase()}_LINKER", compiler)
            commandLine("cargo", "build", "-p", "svm-mobile", "--lib", "--release", "--locked", "--target", target)
        }
        val library = repo.get().asFile.resolve("target/$target/release/libsvm_mobile.so")
        val folder = output.get().asFile.resolve(abi.get()).apply { mkdirs() }
        library.copyTo(folder.resolve(library.name), overwrite = true)
    }
}

/** Generates the Kotlin side of `svm-mobile`. */
abstract class Bindings @Inject constructor(private val exec: ExecOperations) : DefaultTask() {
    @get:Internal abstract val repo: DirectoryProperty
    @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val sources: ConfigurableFileCollection
    @get:OutputDirectory abstract val output: DirectoryProperty

    @TaskAction
    fun generate() {
        val root = repo.get().asFile
        val library = root.resolve("target/debug/" + System.mapLibraryName("svm_mobile"))
        exec.exec {
            workingDir = root
            commandLine("cargo", "build", "-p", "svm-mobile", "--lib", "--locked")
        }
        exec.exec {
            workingDir = root
            commandLine(
                "cargo", "run", "-p", "svm-mobile", "--features", "bindgen", "--bin", "uniffi-bindgen", "--locked",
                "--", "generate", "--library", library.path, "--language", "kotlin", "--no-format",
                "--out-dir", output.get().asFile.path,
            )
        }
    }
}

val bindings = tasks.register<Bindings>("generateBindings") {
    repo = workspace
    sources.from(fileTree(workspace.resolve("crates/svm-mobile")) { include("src/**", "Cargo.toml") })
    output = layout.buildDirectory.dir("generated/svm/kotlin")
}

// One after the other: they share Cargo's target folder.
var previous: TaskProvider<CargoBuild>? = null
val libraries = abis.map { name ->
    val before = previous
    tasks.register<CargoBuild>("cargoBuild-$name") {
        repo = workspace
        abi = name
        minApi = project.the<com.android.build.api.dsl.ApplicationExtension>().defaultConfig.minSdk
        ndk = androidComponents.sdkComponents.ndkDirectory
        output = layout.buildDirectory.dir("generated/svm/jni/$name")
        mustRunAfter(bindings)
        before?.let { mustRunAfter(it) }
    }.also { previous = it }
}

androidComponents.onVariants { variant ->
    variant.sources.kotlin?.addGeneratedSourceDirectory(bindings, Bindings::output)
    libraries.forEach { variant.sources.jniLibs?.addGeneratedSourceDirectory(it, CargoBuild::output) }
}

dependencies {
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.material3)
    implementation(libs.activity.compose)
    implementation(libs.autofill)
    implementation(libs.biometric)
    implementation(libs.camera.camera2)
    implementation(libs.camera.compose)
    implementation(libs.camera.lifecycle)
    implementation(libs.core.ktx)
    implementation(libs.lifecycle.viewmodel.compose)
    implementation(libs.lifecycle.process)
    implementation(libs.jna) { artifact { type = "aar" } }

    testImplementation(libs.junit)
    testImplementation(libs.json)

    androidTestImplementation(platform(libs.compose.bom))
    androidTestImplementation(libs.compose.ui.test)
    androidTestImplementation(libs.androidx.test.runner)
    androidTestImplementation(libs.androidx.test.junit)
    debugImplementation(libs.compose.ui.test.manifest)
}

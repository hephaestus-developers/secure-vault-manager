# JNA finds these by name from native code.
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-keep class uniffi.svm_mobile.** { *; }
-dontwarn java.awt.**

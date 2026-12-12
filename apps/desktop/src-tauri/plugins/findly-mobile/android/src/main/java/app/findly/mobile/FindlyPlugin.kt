package app.findly.mobile

import android.Manifest
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.Settings
import android.webkit.MimeTypeMap
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import com.google.mlkit.vision.common.InputImage
import com.google.mlkit.vision.text.TextRecognition
import com.google.mlkit.vision.text.latin.TextRecognizerOptions
import java.io.File

/** Separate class so FINDLY's provider never clashes with one declared by another library. */
class FindlyFileProvider : FileProvider()

@InvokeArg
class PathArgs {
    var path: String = ""
    var mime: String? = null
}

@InvokeArg
class UrlArgs {
    var url: String = ""
}

@TauriPlugin
class FindlyPlugin(private val activity: Activity) : Plugin(activity) {

    private val recognizer by lazy { TextRecognition.getClient(TextRecognizerOptions.DEFAULT_OPTIONS) }

    private fun hasStorageAccess(): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Environment.isExternalStorageManager()
        } else {
            ContextCompat.checkSelfPermission(activity, Manifest.permission.READ_EXTERNAL_STORAGE) ==
                PackageManager.PERMISSION_GRANTED
        }

    @Command
    fun storageStatus(invoke: Invoke) {
        val ret = JSObject()
        ret.put("granted", hasStorageAccess())
        ret.put("root", Environment.getExternalStorageDirectory().absolutePath)
        invoke.resolve(ret)
    }

    @Command
    fun requestStorage(invoke: Invoke) {
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                try {
                    val intent = Intent(
                        Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                        Uri.parse("package:" + activity.packageName)
                    )
                    activity.startActivity(intent)
                } catch (e: ActivityNotFoundException) {
                    // Some devices only offer the general list.
                    activity.startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION))
                }
            } else {
                ActivityCompat.requestPermissions(
                    activity,
                    arrayOf(Manifest.permission.READ_EXTERNAL_STORAGE),
                    4711
                )
            }
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject(e.message ?: "Could not open the permission screen")
        }
    }

    private fun contentUri(path: String): Uri =
        FileProvider.getUriForFile(activity, activity.packageName + ".findly.files", File(path))

    private fun mimeOf(path: String, given: String?): String {
        if (!given.isNullOrBlank()) return given
        val ext = File(path).extension.lowercase()
        return MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "*/*"
    }

    @Command
    fun openFile(invoke: Invoke) {
        val args = invoke.parseArgs(PathArgs::class.java)
        try {
            val intent = Intent(Intent.ACTION_VIEW).apply {
                setDataAndType(contentUri(args.path), mimeOf(args.path, args.mime))
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            activity.startActivity(intent)
            invoke.resolve()
        } catch (e: ActivityNotFoundException) {
            invoke.reject("No app on this phone can open this type of file.")
        } catch (e: Exception) {
            invoke.reject(e.message ?: "Could not open the file")
        }
    }

    @Command
    fun shareFile(invoke: Invoke) {
        val args = invoke.parseArgs(PathArgs::class.java)
        try {
            val send = Intent(Intent.ACTION_SEND).apply {
                type = mimeOf(args.path, args.mime)
                putExtra(Intent.EXTRA_STREAM, contentUri(args.path))
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
            val chooser = Intent.createChooser(send, File(args.path).name)
            chooser.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            activity.startActivity(chooser)
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject(e.message ?: "Could not share the file")
        }
    }

    @Command
    fun recognizeText(invoke: Invoke) {
        val args = invoke.parseArgs(PathArgs::class.java)
        try {
            val image = InputImage.fromFilePath(activity, Uri.fromFile(File(args.path)))
            recognizer.process(image)
                .addOnSuccessListener { result ->
                    val ret = JSObject()
                    ret.put("text", result.text)
                    invoke.resolve(ret)
                }
                .addOnFailureListener { e -> invoke.reject(e.message ?: "Text recognition failed") }
        } catch (e: Exception) {
            invoke.reject(e.message ?: "Text recognition failed")
        }
    }

    @Command
    fun openUrl(invoke: Invoke) {
        val args = invoke.parseArgs(UrlArgs::class.java)
        try {
            val intent = Intent(Intent.ACTION_VIEW, Uri.parse(args.url))
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            activity.startActivity(intent)
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject(e.message ?: "Could not open the link")
        }
    }
}

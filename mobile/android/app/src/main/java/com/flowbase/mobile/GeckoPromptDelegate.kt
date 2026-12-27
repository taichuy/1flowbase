package com.flowbase.mobile

import android.app.Activity
import android.app.AlertDialog
import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import android.widget.ArrayAdapter
import android.widget.EditText
import android.widget.ListView
import org.mozilla.geckoview.GeckoResult
import org.mozilla.geckoview.GeckoSession
import org.mozilla.geckoview.GeckoSession.PromptDelegate
import org.mozilla.geckoview.GeckoSession.PromptDelegate.*
import java.io.File
import java.util.UUID
import java.util.concurrent.Executors

internal class GeckoPromptDelegate(private val host: Activity) : PromptDelegate {
    private var dialog: AlertDialog? = null
    private var fileResult: ((Intent?) -> Unit)? = null
    private var pickerOpen = false
    private val uploads = mutableListOf<File>()

    private fun show(
        prompt: BasePrompt,
        result: GeckoResult<PromptResponse> = GeckoResult(),
        update: ((BasePrompt) -> Unit)? = null,
        build: AlertDialog.Builder.(GeckoResult<PromptResponse>) -> Unit
    ): GeckoResult<PromptResponse> {
        dialog?.cancel()
        val next = AlertDialog.Builder(host).setTitle(prompt.title).apply { build(result) }.create()
        next.setOnDismissListener {
            if (dialog === next) dialog = null
            if (!prompt.isComplete) result.complete(prompt.dismiss())
        }
        prompt.delegate = object : PromptInstanceDelegate {
            override fun onPromptDismiss(prompt: BasePrompt) = next.dismiss()
            override fun onPromptUpdate(prompt: BasePrompt) {
                if (update == null) return
                next.setOnDismissListener(null)
                next.dismiss()
                update(prompt)
            }
        }
        dialog = next
        next.show()
        return result
    }

    override fun onAlertPrompt(session: GeckoSession, prompt: AlertPrompt) = show(prompt) {
        setMessage(prompt.message).setPositiveButton(android.R.string.ok, null)
    }

    override fun onButtonPrompt(session: GeckoSession, prompt: ButtonPrompt) = show(prompt) { result ->
        setMessage(prompt.message)
        setPositiveButton(android.R.string.ok) { _, _ -> result.complete(prompt.confirm(ButtonPrompt.Type.POSITIVE)) }
        setNegativeButton(android.R.string.cancel) { _, _ -> result.complete(prompt.confirm(ButtonPrompt.Type.NEGATIVE)) }
    }

    override fun onTextPrompt(session: GeckoSession, prompt: TextPrompt) = show(prompt) { result ->
        val text = EditText(host).apply { setSingleLine(); setText(prompt.defaultValue); selectAll() }
        setMessage(prompt.message).setView(text)
        setPositiveButton(android.R.string.ok) { _, _ -> result.complete(prompt.confirm(text.text.toString())) }
        setNegativeButton(android.R.string.cancel, null)
    }

    override fun onChoicePrompt(session: GeckoSession, prompt: ChoicePrompt) = showChoices(prompt, GeckoResult())

    private fun showChoices(
        prompt: ChoicePrompt, result: GeckoResult<PromptResponse>
    ): GeckoResult<PromptResponse> = show(prompt, result, { showChoices(it as ChoicePrompt, result) }) {
        data class Option(val choice: ChoicePrompt.Choice, val label: String, val enabled: Boolean)
        val options = mutableListOf<Option>()
        fun collect(choices: Array<ChoicePrompt.Choice>, prefix: String, enabled: Boolean) {
            for (choice in choices) {
                if (choice.separator) continue
                val label = prefix + choice.label
                val items = choice.items
                if (items == null) options.add(Option(choice, label, enabled && !choice.disabled))
                else collect(items, "$label / ", enabled && !choice.disabled)
            }
        }
        collect(prompt.choices, "", true)
        val multiple = prompt.type == ChoicePrompt.Type.MULTIPLE
        val layout = if (multiple) android.R.layout.simple_list_item_multiple_choice else android.R.layout.simple_list_item_single_choice
        val list = ListView(host)
        list.choiceMode = if (multiple) ListView.CHOICE_MODE_MULTIPLE else ListView.CHOICE_MODE_SINGLE
        list.adapter = object : ArrayAdapter<String>(host, layout, options.map { it.label }) {
            override fun areAllItemsEnabled() = options.all { it.enabled }
            override fun isEnabled(position: Int) = options[position].enabled
        }
        options.forEachIndexed { index, option -> if (option.choice.selected) list.setItemChecked(index, true) }
        if (multiple) {
            setPositiveButton(android.R.string.ok) { _, _ ->
                val ids = options.filterIndexed { index, _ -> list.isItemChecked(index) }.map { it.choice.id }
                result.complete(prompt.confirm(ids.toTypedArray()))
            }
        } else {
            list.setOnItemClickListener { _, _, index, _ ->
                result.complete(prompt.confirm(options[index].choice))
                dialog?.dismiss()
            }
        }
        setView(list).setNegativeButton(android.R.string.cancel, null)
    }

    override fun onFilePrompt(session: GeckoSession, prompt: FilePrompt): GeckoResult<PromptResponse> {
        if (pickerOpen || fileResult != null) return GeckoResult.fromValue(prompt.dismiss())
        val intent = if (prompt.type == FilePrompt.Type.FOLDER) Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
        else Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).apply {
            val types = prompt.mimeTypes.orEmpty().mapNotNull { accept ->
                if (accept.startsWith('.')) MimeTypeMap.getSingleton().getMimeTypeFromExtension(accept.drop(1).lowercase())
                else accept.takeIf { '/' in it }
            }.distinct()
            type = types.singleOrNull() ?: "*/*"
            if (types.size > 1) putExtra(Intent.EXTRA_MIME_TYPES, types.toTypedArray())
            putExtra(Intent.EXTRA_ALLOW_MULTIPLE, prompt.type == FilePrompt.Type.MULTIPLE)
        }
        try {
            host.startActivityForResult(intent, FILE)
        } catch (_: ActivityNotFoundException) {
            return GeckoResult.fromValue(prompt.dismiss())
        }
        pickerOpen = true
        val result = GeckoResult<PromptResponse>()
        fileResult = { data ->
            val clip = data?.clipData
            val uris = if (clip != null) (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri }
                else listOfNotNull(data?.data)
            val valid = uris.isNotEmpty() && uris.all { it.scheme == "content" } &&
                (uris.size == 1 || prompt.type == FilePrompt.Type.MULTIPLE)
            if (!valid || prompt.type == FilePrompt.Type.FOLDER) {
                fileResult = null
                result.complete(if (valid) prompt.confirm(host, uris.toTypedArray()) else prompt.dismiss())
            } else {
                // Gecko 162 resolves file URIs to paths; SAF grants access through ContentResolver.
                io.execute {
                    val directory = File(host.cacheDir, "file-picker-${UUID.randomUUID()}")
                    val files = runCatching {
                        uris.mapIndexed { index, uri -> stage(uri, File(directory, index.toString())) }.toTypedArray()
                    }.getOrNull()
                    host.runOnUiThread {
                        if (files == null || prompt.isComplete) io.execute { directory.deleteRecursively() }
                        if (prompt.isComplete) return@runOnUiThread
                        fileResult = null
                        if (files != null) uploads.add(directory)
                        result.complete(if (files == null) prompt.dismiss() else prompt.confirm(host, files))
                    }
                }
            }
        }
        prompt.delegate = object : PromptInstanceDelegate {
            override fun onPromptDismiss(prompt: BasePrompt) = cancelFile()
        }
        return result
    }

    fun onFileResult(data: Intent?) {
        pickerOpen = false
        fileResult?.invoke(data)
    }

    private fun stage(uri: Uri, directory: File): Uri {
        val resolver = host.contentResolver
        val name = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        }?.let { File(it).name }?.takeUnless { it.isEmpty() || it == "." || it == ".." } ?: "upload"
        directory.mkdirs()
        val target = File(directory, name)
        requireNotNull(resolver.openInputStream(uri)).use { input ->
            target.outputStream().use { output -> input.copyTo(output) }
        }
        return Uri.fromFile(target)
    }

    private fun cancelFile() {
        val finish = fileResult ?: return
        finish(null)
        if (pickerOpen) host.finishActivity(FILE)
    }

    fun close() {
        dialog?.dismiss()
        cancelFile()
        if (uploads.isNotEmpty()) {
            val previous = uploads.toList()
            uploads.clear()
            io.execute { previous.forEach { it.deleteRecursively() } }
        }
    }

    companion object {
        const val FILE = 12
        private val io = Executors.newSingleThreadExecutor()
    }
}

// SPDX-License-Identifier: MIT
#include "encryption.hpp"
#include <cstring>
#include <string>
#include <sys/mman.h>
#include <sys/utsname.h>
#include <sys/stat.h>
#include <unistd.h>

namespace uke::gtkui {
namespace {
constexpr auto helper = "/usr/libexec/uke-control-gtk/root-encryption";
constexpr auto pending = "uke-encryption-pending";

void notify(GtkWidget *parent, const char *title, const char *message) {
  if (!gtk_widget_get_visible(parent))
    return;
  auto *dialog = ADW_ALERT_DIALOG(adw_alert_dialog_new(title, message));
  adw_alert_dialog_add_response(dialog, "close", "Close");
  adw_dialog_present(ADW_DIALOG(dialog), parent);
}

void complete(GObject *process, GAsyncResult *result, gpointer data) {
  auto *parent = GTK_WIDGET(data);
  auto *child = G_SUBPROCESS(process);
  bool ok = g_subprocess_communicate_finish(child, result, nullptr, nullptr, nullptr) &&
            g_subprocess_get_successful(child);
  g_object_set_data(G_OBJECT(parent), pending, nullptr);
  if (ok)
    notify(parent, "Restart requested", "Keep the device connected to power.");
  else
    notify(parent, "Encryption request did not complete",
           "Check authorization, the password, power and both boot slots. "
           "Check the disk state before trying again.");
  g_object_unref(parent);
}

struct Secret {
  char bytes[4096];
  static void clear(gpointer data) {
    explicit_bzero(data, sizeof(Secret));
    munlock(data, sizeof(Secret));
    g_free(data);
  }
};

void respond(AdwAlertDialog *dialog, const char *response, gpointer data) {
  auto *parent = GTK_WIDGET(data);
  auto *entry = GTK_EDITABLE(adw_alert_dialog_get_extra_child(dialog));
  const char *action = encrypted_root() ? "decrypt" : "encrypt";
  if (strcmp(response, action) || g_object_get_data(G_OBJECT(parent), pending) ||
      !can_offer_encryption()) {
    gtk_editable_set_text(entry, "");
    return;
  }
  const char *text = gtk_editable_get_text(entry);
  size_t length = strlen(text);
  if (length < 12 || length > sizeof(Secret)) {
    gtk_editable_set_text(entry, "");
    notify(parent, "Password length", "The password must be 12 to 4096 bytes.");
    return;
  }
  auto *secret = g_new(Secret, 1);
  if (mlock(secret, sizeof(Secret))) {
    g_free(secret);
    gtk_editable_set_text(entry, "");
    notify(parent, "Request unavailable", "Could not protect the password buffer.");
    return;
  }
  memcpy(secret->bytes, text, length);
  gtk_editable_set_text(entry, "");
  GBytes *input = g_bytes_new_with_free_func(secret->bytes, length, Secret::clear, secret);
  auto *child = g_subprocess_new(G_SUBPROCESS_FLAGS_STDIN_PIPE, nullptr,
      "/usr/bin/pkexec", "--disable-internal-agent", helper, action, nullptr);
  if (child) {
    g_object_set_data(G_OBJECT(parent), pending, GINT_TO_POINTER(1));
    g_subprocess_communicate_async(child, input, nullptr, complete, g_object_ref(parent));
    g_object_unref(child);
  } else {
    notify(parent, "Request unavailable", "Could not start administrator authorization.");
  }
  g_bytes_unref(input);
}
} // namespace

bool encrypted_root() {
  struct stat mapping{}, root{};
  return !stat("/dev/mapper/uke-root", &mapping) && S_ISBLK(mapping.st_mode) &&
         !stat("/", &root) && mapping.st_rdev == root.st_dev;
}

bool can_offer_encryption() {
  utsname system{};
  if (uname(&system) || strchr(system.release, '/') || geteuid() == 0 ||
      access(helper, X_OK) || access("/dev/uke-hwkm-luks", F_OK) ||
      (!access("/dev/mapper/uke-root", F_OK) && !encrypted_root()))
    return false;
  const auto setup = std::string("/usr/libexec/senemos-uke/") + system.release + "/root-setup";
  return !access(setup.c_str(), X_OK);
}

void review_encryption(GtkWidget *parent) {
  if (g_object_get_data(G_OBJECT(parent), pending) || !can_offer_encryption())
    return;
  bool decrypt = encrypted_root();
  auto *dialog = ADW_ALERT_DIALOG(adw_alert_dialog_new(
      decrypt ? "Decrypt Linux disk and restart?" : "Encrypt Linux disk and restart?",
      decrypt ? "Decryption removes protection at rest. Back up your files first. "
      "Use the original recovery password. Both boot slots must be compatible. "
      "Charge to at least 80% and keep external power connected." :
      "Back up your data first. Both boot slots need compatible kernels. "
      "Connect power, charge to at least 80% and keep power connected.\n\n"
      "Use your account password (at least 12 bytes). Keep it for recovery "
      "even if you change your login password later. Hardware unlocks the disk "
      "at boot. An unlocked bootloader limits protection."));
  auto *entry = gtk_password_entry_new();
  g_object_set(entry, "placeholder-text", decrypt ? "Recovery password" : "Account password", nullptr);
  adw_alert_dialog_set_extra_child(dialog, entry);
  adw_alert_dialog_add_response(dialog, "cancel", "Cancel");
  const char *action = decrypt ? "decrypt" : "encrypt";
  adw_alert_dialog_add_response(dialog, action, decrypt ? "Decrypt and Restart" : "Encrypt and Restart");
  adw_alert_dialog_set_response_appearance(dialog, action, ADW_RESPONSE_DESTRUCTIVE);
  adw_alert_dialog_set_default_response(dialog, "cancel");
  adw_alert_dialog_set_close_response(dialog, "cancel");
  g_signal_connect_object(dialog, "response", G_CALLBACK(respond), parent, G_CONNECT_DEFAULT);
  adw_dialog_present(ADW_DIALOG(dialog), parent);
}
} // namespace uke::gtkui

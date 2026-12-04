#define POLKIT_AGENT_I_KNOW_API_IS_SUBJECT_TO_CHANGE
#include <memory>
#include <polkitagent/polkitagent.h>
#include <string>
#include <unistd.h>
#include <vector>

namespace {

// This listener and all of its session callbacks run on the launcher's GLib main context.
using Publish = void (*)(void *, const char *, const char *, const char *const *, unsigned, bool);

struct Agent {
    Publish publish;
    void *data;
    guint caller_pid = 0;
    gpointer registration = nullptr;
    GTask *task = nullptr;
    PolkitAgentSession *session = nullptr;
    gulong cancel_handler = 0;
    std::vector<PolkitIdentity *> identities;
    gchar *cookie = nullptr;
    bool awaiting_response = false;
};

struct Listener {
    PolkitAgentListener parent;
    Agent *agent;
};

using ListenerClass = PolkitAgentListenerClass;
G_DEFINE_TYPE(Listener, listener, POLKIT_AGENT_TYPE_LISTENER)

void finish(Agent &agent, bool authenticated) noexcept {
    if (agent.task == nullptr) {
        return;
    }
    auto *task = agent.task;
    agent.task = nullptr;
    agent.caller_pid = 0;
    g_signal_handler_disconnect(g_task_get_cancellable(task), agent.cancel_handler);
    for (auto *identity : agent.identities) {
        g_object_unref(identity);
    }
    agent.identities.clear();
    g_clear_pointer(&agent.cookie, g_free);
    agent.awaiting_response = false;
    g_clear_object(&agent.session);
    agent.publish(agent.data, "closed", "", nullptr, 0, false);
    if (authenticated) {
        g_task_return_boolean(task, TRUE);
    } else {
        g_task_return_error(task, g_error_new_literal(POLKIT_ERROR, POLKIT_ERROR_CANCELLED, "Authentication was cancelled or failed"));
    }
    g_object_unref(task);
}

void completed(PolkitAgentSession * /*session*/, gboolean authenticated, Agent *agent) noexcept {
    finish(*agent, authenticated != FALSE);
}

void cancel(Agent &agent) noexcept {
    if (agent.session != nullptr) {
        // cancel emits completed synchronously. Keep the signal source alive.
        auto *session = static_cast<PolkitAgentSession *>(g_object_ref(agent.session));
        polkit_agent_session_cancel(session);
        g_object_unref(session);
    } else {
        finish(agent, false);
    }
}

void cancelled(GCancellable * /*cancellable*/, Agent *agent) noexcept {
    cancel(*agent);
}

void request(PolkitAgentSession * /*session*/, const gchar *prompt, gboolean echo, Agent *agent) noexcept {
    agent->awaiting_response = true;
    agent->publish(agent->data, "prompt", prompt, nullptr, 0, echo != FALSE);
}

void notice(PolkitAgentSession * /*session*/, const gchar *text, Agent *agent) noexcept {
    agent->publish(agent->data, "notice", text, nullptr, 0, false);
}

void choose(Agent &agent, unsigned index) noexcept {
    if (agent.task == nullptr || agent.session != nullptr || index >= agent.identities.size()) {
        return;
    }
    agent.session = polkit_agent_session_new(agent.identities.at(index), agent.cookie);
    g_signal_connect(agent.session, "request", G_CALLBACK(request), &agent);
    g_signal_connect(agent.session, "show-info", G_CALLBACK(notice), &agent);
    g_signal_connect(agent.session, "show-error", G_CALLBACK(notice), &agent);
    g_signal_connect(agent.session, "completed", G_CALLBACK(completed), &agent);
    // Initiation can complete immediately if the authentication helper cannot start.
    auto *session = static_cast<PolkitAgentSession *>(g_object_ref(agent.session));
    polkit_agent_session_initiate(session);
    g_object_unref(session);
}

void begin(PolkitAgentListener *listener_object, const gchar *action, const gchar * /*message*/, const gchar * /*icon_name*/, PolkitDetails *details, const gchar *cookie, GList *identities, GCancellable *cancellable, GAsyncReadyCallback callback, gpointer data) noexcept {
    auto &agent = *reinterpret_cast<Listener *>(listener_object)->agent;
    auto *task = g_task_new(listener_object, cancellable, callback, data);
    // The authority does not forward pkexec's "program" detail to agents.
    // Match the pkexec child, in addition to the process scope of the registration.
    const auto *caller = polkit_details_lookup(details, "polkit.caller-pid");
    if (agent.caller_pid == 0 || agent.task != nullptr || g_strcmp0(action, "org.freedesktop.policykit.exec") != 0 || (caller != nullptr && std::to_string(agent.caller_pid) != caller)) {
        g_task_return_error(task, g_error_new_literal(POLKIT_ERROR, POLKIT_ERROR_NOT_AUTHORIZED, "Not a FrostNova elevation request"));
        g_object_unref(task);
        return;
    }
    std::vector<const char *> names;
    for (const auto *item = identities; item != nullptr; item = item->next) {
        if (!POLKIT_IS_UNIX_USER(item->data)) {
            continue;
        }
        const auto *name = polkit_unix_user_get_name(POLKIT_UNIX_USER(item->data));
        if (name == nullptr) {
            continue;
        }
        names.push_back(name);
        agent.identities.push_back(static_cast<PolkitIdentity *>(g_object_ref(item->data)));
    }
    agent.task = task;
    agent.cancel_handler = g_signal_connect(cancellable, "cancelled", G_CALLBACK(cancelled), &agent);
    agent.cookie = g_strdup(cookie);
    if (names.empty() || g_cancellable_is_cancelled(cancellable) != FALSE) {
        finish(agent, false);
        return;
    }
    agent.publish(agent.data, "begin", "", names.data(), static_cast<unsigned>(names.size()), false);
    if (names.size() == 1) {
        choose(agent, 0);
    }
}

auto begin_finish(PolkitAgentListener * /*listener_object*/, GAsyncResult *result, GError **error) noexcept -> gboolean {
    return g_task_propagate_boolean(G_TASK(result), error);
}

void listener_init(Listener * /*listener_object*/) {}

void listener_class_init(ListenerClass *klass) {
    klass->initiate_authentication = begin;
    klass->initiate_authentication_finish = begin_finish;
}

} // namespace

extern "C" {

auto fn_polkit_register(Publish publish, void *data, GError **error) noexcept -> void * {
    auto agent = std::make_unique<Agent>(publish, data);
    auto *listener_object = reinterpret_cast<Listener *>(g_object_new_with_properties(listener_get_type(), 0, nullptr, nullptr));
    listener_object->agent = agent.get();
    // pkexec uses its parent process as the authorization subject.
    auto *subject = polkit_unix_process_new_for_owner(getpid(), 0, static_cast<gint>(getuid()));
    agent->registration = polkit_agent_listener_register(POLKIT_AGENT_LISTENER(listener_object), POLKIT_AGENT_REGISTER_FLAGS_NONE, subject, "/me/nexryai/frostnova/AuthenticationAgent", nullptr, error);
    g_object_unref(subject);
    g_object_unref(listener_object);
    return agent->registration != nullptr ? agent.release() : nullptr;
}

void fn_polkit_expect_caller(void *handle, unsigned pid) noexcept {
    static_cast<Agent *>(handle)->caller_pid = pid;
}

void fn_polkit_choose(void *handle, unsigned index) noexcept {
    choose(*static_cast<Agent *>(handle), index);
}

void fn_polkit_response(void *handle, const char *text) noexcept {
    auto &agent = *static_cast<Agent *>(handle);
    if (!agent.awaiting_response) {
        return;
    }
    agent.awaiting_response = false;
    polkit_agent_session_response(agent.session, text);
}

void fn_polkit_cancel(void *handle) noexcept {
    auto &agent = *static_cast<Agent *>(handle);
    agent.caller_pid = 0;
    cancel(agent);
}

void fn_polkit_unregister(void *handle) noexcept {
    const std::unique_ptr<Agent> agent(static_cast<Agent *>(handle));
    cancel(*agent);
    polkit_agent_listener_unregister(agent->registration);
}

} // extern "C"

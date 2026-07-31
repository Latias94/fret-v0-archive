#[cfg(feature = "case-action-context-app-mut")]
#[path = "../cases/action_context_app_mut/src/lib.rs"]
mod action_context_app_mut;
#[cfg(feature = "case-action-context-deref")]
#[path = "../cases/action_context_deref/src/lib.rs"]
mod action_context_deref;
#[cfg(feature = "case-application-execution-late-install")]
#[path = "../cases/application_execution_late_install/src/lib.rs"]
mod application_execution_late_install;
#[cfg(feature = "case-application-execution-ports")]
#[path = "../cases/application_execution_ports/src/lib.rs"]
mod application_execution_ports;
#[cfg(feature = "case-application-raw-subscription-registration")]
#[path = "../cases/application_raw_subscription_registration/src/lib.rs"]
mod application_raw_subscription_registration;
#[cfg(feature = "case-selectable-text-state-private")]
#[path = "../cases/selectable_text_state_private/src/lib.rs"]
mod selectable_text_state_private;
#[cfg(feature = "case-virtual-list-state-private")]
#[path = "../cases/virtual_list_state_private/src/lib.rs"]
mod virtual_list_state_private;
#[cfg(feature = "case-element-state-access-private")]
#[path = "../cases/element_state_access_private/src/lib.rs"]
mod element_state_access_private;
#[cfg(feature = "case-element-context-with-state-removed")]
#[path = "../cases/element_context_with_state_removed/src/lib.rs"]
mod element_context_with_state_removed;
#[cfg(feature = "case-element-context-with-state-for-removed")]
#[path = "../cases/element_context_with_state_for_removed/src/lib.rs"]
mod element_context_with_state_for_removed;
#[cfg(feature = "case-component-app-mut")]
#[path = "../cases/component_app_mut/src/lib.rs"]
mod component_app_mut;
#[cfg(feature = "case-component-as-mut")]
#[path = "../cases/component_as_mut/src/lib.rs"]
mod component_as_mut;
#[cfg(feature = "case-component-deref")]
#[path = "../cases/component_deref/src/lib.rs"]
mod component_deref;
#[cfg(feature = "case-component-element-context")]
#[path = "../cases/component_element_context/src/lib.rs"]
mod component_element_context;
#[cfg(feature = "case-component-element-context-alias")]
#[path = "../cases/component_element_context_alias/src/lib.rs"]
mod component_element_context_alias;
#[cfg(feature = "case-component-entity-read")]
#[path = "../cases/component_entity_read/src/lib.rs"]
mod component_entity_read;
#[cfg(feature = "case-component-extension-mutation")]
#[path = "../cases/component_extension_mutation/src/lib.rs"]
mod component_extension_mutation;
#[cfg(feature = "case-component-local-state")]
#[path = "../cases/component_local_state/src/lib.rs"]
mod component_local_state;
#[cfg(feature = "case-component-platform")]
#[path = "../cases/component_platform/src/lib.rs"]
mod component_platform;
#[cfg(feature = "case-component-renderer")]
#[path = "../cases/component_renderer/src/lib.rs"]
mod component_renderer;
#[cfg(feature = "case-component-subscribe")]
#[path = "../cases/component_subscribe/src/lib.rs"]
mod component_subscribe;
#[cfg(feature = "case-component-task")]
#[path = "../cases/component_task/src/lib.rs"]
mod component_task;
#[cfg(feature = "case-component-imperative-subscription")]
#[path = "../cases/component_imperative_subscription/src/lib.rs"]
mod component_imperative_subscription;
#[cfg(feature = "case-local-driver-construction")]
#[path = "../cases/local_driver_construction/src/lib.rs"]
mod local_driver_construction;
#[cfg(feature = "case-source-descriptor-construction")]
#[path = "../cases/source_descriptor_construction/src/lib.rs"]
mod source_descriptor_construction;
#[cfg(feature = "case-send-driver-construction")]
#[path = "../cases/send_driver_construction/src/lib.rs"]
mod send_driver_construction;
#[cfg(feature = "case-subscription-detach")]
#[path = "../cases/subscription_detach/src/lib.rs"]
mod subscription_detach;
#[cfg(feature = "case-multiple-roots")]
#[path = "../cases/multiple_roots/src/lib.rs"]
mod multiple_roots;
#[cfg(feature = "case-overlap")]
#[path = "../cases/overlap/src/lib.rs"]
mod overlap;
#[cfg(feature = "case-prepared-authority-abandon")]
#[path = "../cases/prepared_authority_abandon/src/lib.rs"]
mod prepared_authority_abandon;
#[cfg(feature = "case-prepared-authority-drop")]
#[path = "../cases/prepared_authority_drop/src/lib.rs"]
mod prepared_authority_drop;
#[cfg(feature = "case-prepared-close-window")]
#[path = "../cases/prepared_close_window/src/lib.rs"]
mod prepared_close_window;
#[cfg(feature = "case-prepared-entity-mutation")]
#[path = "../cases/prepared_entity_mutation/src/lib.rs"]
mod prepared_entity_mutation;
#[cfg(feature = "case-prepared-resource-mutation")]
#[path = "../cases/prepared_resource_mutation/src/lib.rs"]
mod prepared_resource_mutation;
#[cfg(feature = "case-prepared-scope-rebind")]
#[path = "../cases/prepared_scope_rebind/src/lib.rs"]
mod prepared_scope_rebind;
#[cfg(feature = "case-published-swap-overlap")]
#[path = "../cases/published_swap_overlap/src/lib.rs"]
mod published_swap_overlap;
#[cfg(feature = "case-raw-subscription-capabilities")]
#[path = "../cases/raw_subscription_capabilities/src/lib.rs"]
mod raw_subscription_capabilities;
#[cfg(feature = "case-raw-subscription-ticket")]
#[path = "../cases/raw_subscription_ticket/src/lib.rs"]
mod raw_subscription_ticket;
#[cfg(feature = "case-view-app-mut")]
#[path = "../cases/view_app_mut/src/lib.rs"]
mod view_app_mut;
#[cfg(feature = "case-view-as-mut")]
#[path = "../cases/view_as_mut/src/lib.rs"]
mod view_as_mut;
#[cfg(feature = "case-view-deref")]
#[path = "../cases/view_deref/src/lib.rs"]
mod view_deref;
#[cfg(feature = "case-view-element-context")]
#[path = "../cases/view_element_context/src/lib.rs"]
mod view_element_context;
#[cfg(feature = "case-view-extension-mutation")]
#[path = "../cases/view_extension_mutation/src/lib.rs"]
mod view_extension_mutation;
#[cfg(feature = "case-view-listener-app-mut")]
#[path = "../cases/view_listener_app_mut/src/lib.rs"]
mod view_listener_app_mut;
#[cfg(feature = "case-view-listener-borrow-escape")]
#[path = "../cases/view_listener_borrow_escape/src/lib.rs"]
mod view_listener_borrow_escape;
#[cfg(feature = "case-view-listener-clone")]
#[path = "../cases/view_listener_clone/src/lib.rs"]
mod view_listener_clone;
#[cfg(feature = "case-view-listener-scope")]
#[path = "../cases/view_listener_scope/src/lib.rs"]
mod view_listener_scope;
#[cfg(feature = "case-view-listener-send")]
#[path = "../cases/view_listener_send/src/lib.rs"]
mod view_listener_send;
#[cfg(feature = "case-view-local-state")]
#[path = "../cases/view_local_state/src/lib.rs"]
mod view_local_state;
#[cfg(feature = "case-view-platform")]
#[path = "../cases/view_platform/src/lib.rs"]
mod view_platform;
#[cfg(feature = "case-view-renderer")]
#[path = "../cases/view_renderer/src/lib.rs"]
mod view_renderer;
#[cfg(feature = "case-view-task")]
#[path = "../cases/view_task/src/lib.rs"]
mod view_task;
#[cfg(feature = "case-view-imperative-subscription")]
#[path = "../cases/view_imperative_subscription/src/lib.rs"]
mod view_imperative_subscription;
#[cfg(feature = "case-view-subscribe")]
#[path = "../cases/view_subscribe/src/lib.rs"]
mod view_subscribe;
#[cfg(feature = "case-update-task")]
#[path = "../cases/update_task/src/lib.rs"]
mod update_task;
#[cfg(feature = "case-task-generic")]
#[path = "../cases/task_generic/src/lib.rs"]
mod task_generic;
#[cfg(feature = "case-task-detach")]
#[path = "../cases/task_detach/src/lib.rs"]
mod task_detach;
#[cfg(feature = "case-ui-action-host")]
#[path = "../cases/ui_action_host/src/lib.rs"]
mod ui_action_host;
#[cfg(feature = "case-ui-host")]
#[path = "../cases/ui_host/src/lib.rs"]
mod ui_host;
#[cfg(feature = "case-update-subscribe")]
mod entity_source_adapter;
#[cfg(feature = "case-update-subscribe")]
#[path = "../cases/update_subscribe/src/lib.rs"]
mod update_subscribe;
#[cfg(feature = "case-window-ui-prepare")]
#[path = "../cases/window_ui_prepare/src/lib.rs"]
mod window_ui_prepare;
#[cfg(feature = "case-window-ui-tree-mut")]
#[path = "../cases/window_ui_tree_mut/src/lib.rs"]
mod window_ui_tree_mut;
#[cfg(feature = "case-window-ui-with-current-mut")]
#[path = "../cases/window_ui_with_current_mut/src/lib.rs"]
mod window_ui_with_current_mut;

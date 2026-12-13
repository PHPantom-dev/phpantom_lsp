//! The class backing a component view puts its public members in the
//! template's scope: a Blade component's public properties and
//! argument-less public methods, and a Livewire component's public
//! properties plus the component instance.

#[cfg(test)]
mod tests {
    use crate::common::message_text;
    use crate::common::{
        BLADE_COMPONENT_COMPOSER, ILLUMINATE_COMPONENT_STUB, LIVEWIRE_COMPONENT_STUB,
        blade_undefined_variables, completion_response, create_psr4_workspace, goto_definition_at,
        markup_hover_at, open_blade_template, open_php_at, response_labels,
    };
    use tower_lsp_server::LanguageServer;
    use tower_lsp_server::gen_lsp_types::*;

    const INVOKABLE_STUB: &str = "<?php\nnamespace Illuminate\\View;\n\
        class InvokableComponentVariable {\n\
            /** @return mixed */ public function __invoke() {}\n\
            public function resolveDisplayableValue(): string { return ''; }\n\
            public function __toString(): string { return ''; }\n\
        }\n";

    const ORDER_CLASS: &str =
        "<?php\nnamespace App\\Models;\nclass Order { public string $reference = ''; }\n";

    fn component_workspace(template: &str) -> (phpantom_lsp::Backend, tempfile::TempDir) {
        let (backend, dir) = create_psr4_workspace(
            BLADE_COMPONENT_COMPOSER,
            &[
                (
                    "stubs/Illuminate/View/Component.php",
                    ILLUMINATE_COMPONENT_STUB,
                ),
                (
                    "stubs/Illuminate/View/InvokableComponentVariable.php",
                    INVOKABLE_STUB,
                ),
                ("stubs/Livewire/Component.php", LIVEWIRE_COMPONENT_STUB),
                ("app/Models/Order.php", ORDER_CLASS),
                (
                    "app/View/Components/OrderCard.php",
                    "<?php\nnamespace App\\View\\Components;\n\
                     use App\\Models\\Order;\n\
                     use Illuminate\\View\\Component;\n\
                     class OrderCard extends Component {\n\
                         public ?self $next = null;\n\
                         public function __construct(public Order $order, public string $label = 'Order') {}\n\
                         public function currentOrder(): Order { return $this->order; }\n\
                         /** @return list<Order> */\n\
                         public function orders(): array { return [$this->order]; }\n\
                         public function globalOrder(): \\Order { return new \\Order(); }\n\
                         public function sameCard(): static { return $this; }\n\
                         public function untyped() {}\n\
                         public function optionalOrder(?Order $fallback = null): Order { return $fallback ?? $this->order; }\n\
                         public function variadicOrder(Order ...$orders): Order { return $this->order; }\n\
                         public function total(): string { return '0.00'; }\n\
                         public function formatted(string $currency): string { return ''; }\n\
                         protected function internal(): string { return ''; }\n\
                         public static function make(): string { return ''; }\n\
                         public function render() {}\n\
                     }\n",
                ),
                ("resources/views/components/order-card.blade.php", template),
            ],
        );
        (backend, dir)
    }

    /// A public property of the backing class types the matching variable
    /// in the component's own template.
    #[tokio::test]
    async fn a_public_property_types_the_template_variable() {
        let (backend, _dir) = component_workspace("<p>{{ $order->reference }}</p>\n");
        let uri =
            open_blade_template(&backend, "resources/views/components/order-card.blade.php").await;

        let hover = markup_hover_at(&backend, &uri, 0, 8).await;
        assert!(
            hover.contains("App\\Models") && hover.contains("Order"),
            "$order should be typed from the backing class, got: {hover}"
        );
        assert!(
            blade_undefined_variables(&backend, &uri).is_empty(),
            "no variable of the backing class may be reported undefined: {:?}",
            blade_undefined_variables(&backend, &uri)
        );
    }

    /// Blade merges an argument-less public method into the view data as
    /// an invokable variable, so both `{{ $total }}` and `{{ $total() }}`
    /// are legitimate. A method that requires an argument is not a
    /// variable at all.
    #[tokio::test]
    async fn argument_less_methods_become_variables_and_others_do_not() {
        let (backend, _dir) =
            component_workspace("{{ $total }}\n{{ $total() }}\n{{ $formatted }}\n");
        let uri =
            open_blade_template(&backend, "resources/views/components/order-card.blade.php").await;

        let hover = markup_hover_at(&backend, &uri, 0, 7).await;
        assert!(
            hover.contains("InvokableComponentVariable<string>"),
            "$total should be the wrapper Blade merges in, got: {hover}"
        );

        let undefined = blade_undefined_variables(&backend, &uri);
        assert!(
            !undefined.iter().any(|m| m.contains("$total")),
            "$total is view data: {undefined:?}"
        );
        assert!(
            undefined.iter().any(|m| m.contains("$formatted")),
            "a method that requires an argument is not view data: {undefined:?}"
        );
    }

    #[tokio::test]
    async fn component_method_results_offer_and_check_their_own_members() {
        let (backend, dir) = component_workspace(
            "{{ $currentOrder()->reference }}\n\
             {{ $currentOrder()->missing }}\n\
             {{ $orders()[0]->reference }}\n\
             {{ $currentOrder->resolveDisplayableValue() }}\n\
             @use('App\\Models\\Order')\n\
             {{ $globalOrder()->number }}\n",
        );
        open_php_at(
            &backend,
            &dir,
            "Order.php",
            "<?php class Order { public int $number; }",
        )
        .await;
        let uri =
            open_blade_template(&backend, "resources/views/components/order-card.blade.php").await;
        for (line, prefix, expected) in [
            (0, "{{ $currentOrder()->", "reference"),
            (2, "{{ $orders()[0]->", "reference"),
            (3, "{{ $currentOrder->", "resolveDisplayableValue()"),
            (5, "{{ $globalOrder()->", "number"),
        ] {
            let labels = response_labels(
                completion_response(&backend, &uri, line, prefix.len() as u32, None).await,
            );
            assert!(
                labels.iter().any(|l| l == expected),
                "{prefix} should offer {expected}: {labels:?}"
            );
        }
        let php = backend.blade_virtual_php(uri.as_str()).unwrap();
        let mut diagnostics = Vec::new();
        backend.collect_unknown_member_diagnostics(uri.as_str(), &php, &mut diagnostics);
        let messages: Vec<_> = diagnostics
            .iter()
            .map(|d| message_text(&d.message))
            .collect();
        assert_eq!(messages.len(), 1, "{messages:?}");
        assert!(
            messages[0].contains("Order") && messages[0].contains("missing"),
            "{messages:?}"
        );
    }

    #[tokio::test]
    async fn component_method_variables_follow_the_runtime_callable_kind() {
        let (backend, _dir) = component_workspace(
            "{{ $optionalOrder }}\n{{ $variadicOrder }}\n{{ $untyped }}\n{{ $sameCard()->label }}\n",
        );
        let uri =
            open_blade_template(&backend, "resources/views/components/order-card.blade.php").await;
        for (line, signature) in [
            (0, "Closure(?Order=): Order"),
            (1, "Closure(Order...): Order"),
        ] {
            let hover = markup_hover_at(&backend, &uri, line, 7).await;
            assert!(hover.contains(signature), "{hover}");
        }
        let untyped = markup_hover_at(&backend, &uri, 2, 7).await;
        assert!(
            untyped.contains("InvokableComponentVariable<mixed>"),
            "{untyped}"
        );
        let labels = response_labels(
            completion_response(&backend, &uri, 3, "{{ $sameCard()->".len() as u32, None).await,
        );
        assert!(labels.iter().any(|l| l == "label"), "{labels:?}");
    }

    /// The view has no class of its own, so `self` in a property's type
    /// names the component.
    #[tokio::test]
    async fn a_property_typed_self_names_the_component() {
        let (backend, _dir) = component_workspace("{{ $next->label }}\n");
        let uri =
            open_blade_template(&backend, "resources/views/components/order-card.blade.php").await;
        let labels = response_labels(
            completion_response(&backend, &uri, 0, "{{ $next->".len() as u32, None).await,
        );
        assert!(labels.iter().any(|l| l == "label"), "{labels:?}");
        assert!(labels.iter().any(|l| l == "currentOrder()"), "{labels:?}");
    }

    /// Laravel hands the view the component itself, never a specialisation
    /// of it, so a member typed by one of the component's `@template`s reads
    /// as the template's default, else its bound, else `mixed`. Nothing in
    /// the view binds a method's own `@template`s either.
    #[tokio::test]
    async fn component_template_parameters_read_as_their_defaults_or_bounds() {
        let (backend, _dir) = create_psr4_workspace(
            BLADE_COMPONENT_COMPOSER,
            &[
                (
                    "stubs/Illuminate/View/Component.php",
                    ILLUMINATE_COMPONENT_STUB,
                ),
                (
                    "stubs/Illuminate/View/InvokableComponentVariable.php",
                    INVOKABLE_STUB,
                ),
                ("app/Models/Order.php", ORDER_CLASS),
                (
                    "app/View/Components/ItemCard.php",
                    "<?php\nnamespace App\\View\\Components;\n\
                     use App\\Models\\Order;\n\
                     use Illuminate\\View\\Component;\n\
                     /**\n\
                      * @template TItem of Order\n\
                      * @template TExtra\n\
                      * @template TFallback of object = Order\n\
                      */\n\
                     class ItemCard extends Component {\n\
                         /** @var TItem */ public $item;\n\
                         /** @var TExtra */ public $extra;\n\
                         /** @var TFallback */ public $fallback;\n\
                         /** @return TItem */ public function current() { return $this->item; }\n\
                         /** @return list<TItem> */ public function all(): array { return [$this->item]; }\n\
                         /**\n\
                          * @param TItem|null $other\n\
                          * @return TItem\n\
                          */\n\
                         public function either($other = null) { return $other ?? $this->item; }\n\
                         /**\n\
                          * @template TPicked of Order\n\
                          * @return TPicked\n\
                          */\n\
                         public function picked() { return $this->item; }\n\
                         /**\n\
                          * @template TAnything\n\
                          * @return TAnything\n\
                          */\n\
                         public function anything() { return null; }\n\
                         /**\n\
                          * @template TGiven of Order\n\
                          * @param TGiven|null $given\n\
                          * @return TGiven\n\
                          */\n\
                         public function given($given = null) { return $given ?? $this->item; }\n\
                         public function render() {}\n\
                     }\n",
                ),
                (
                    "resources/views/components/item-card.blade.php",
                    "{{ $item->reference }}\n\
                     {{ $extra }}\n\
                     {{ $fallback->reference }}\n\
                     {{ $current()->reference }}\n\
                     {{ $all()[0]->reference }}\n\
                     {{ $either }}\n\
                     {{ $picked()->reference }}\n\
                     {{ $anything }}\n\
                     {{ $given }}\n",
                ),
            ],
        );
        let uri =
            open_blade_template(&backend, "resources/views/components/item-card.blade.php").await;

        for (line, prefix) in [
            (0, "{{ $item->"),
            (2, "{{ $fallback->"),
            (3, "{{ $current()->"),
            (4, "{{ $all()[0]->"),
            (6, "{{ $picked()->"),
        ] {
            let labels = response_labels(
                completion_response(&backend, &uri, line, prefix.len() as u32, None).await,
            );
            assert!(
                labels.iter().any(|l| l == "reference"),
                "{prefix} should offer reference: {labels:?}"
            );
        }
        for (line, expected) in [
            (1, "mixed"),
            (5, "Closure(Order|null=): Order"),
            (7, "InvokableComponentVariable<mixed>"),
            (8, "Closure(Order|null=): Order"),
        ] {
            let hover = markup_hover_at(&backend, &uri, line, 7).await;
            assert!(hover.contains(expected), "{hover}");
        }
    }

    /// Framework plumbing (`render()`, `data()`), non-public members, and
    /// static members are not view data.
    #[tokio::test]
    async fn framework_and_non_public_members_stay_out_of_scope() {
        let (backend, _dir) =
            component_workspace("{{ $render }}{{ $data }}{{ $internal }}{{ $make }}\n");
        let uri =
            open_blade_template(&backend, "resources/views/components/order-card.blade.php").await;

        let undefined = blade_undefined_variables(&backend, &uri);
        for name in ["$render", "$data", "$internal", "$make"] {
            assert!(
                undefined.iter().any(|m| m.contains(name)),
                "{name} must not be declared by the backing class: {undefined:?}"
            );
        }
    }

    /// The template's own `@props` default wins over the class member of
    /// the same name: the template is closer to the body than the class.
    #[tokio::test]
    async fn a_props_entry_wins_over_the_class_member() {
        let (backend, _dir) =
            component_workspace("@props(['label' => 0])\n{{ $label }}\n{{ $order }}\n");
        let uri =
            open_blade_template(&backend, "resources/views/components/order-card.blade.php").await;

        let hover = markup_hover_at(&backend, &uri, 1, 7).await;
        assert!(
            !hover.contains("string"),
            "the @props default should type $label, not the class property: {hover}"
        );
        // The names @props leaves out still come from the class.
        let order = markup_hover_at(&backend, &uri, 2, 7).await;
        assert!(
            order.contains("App\\Models") && order.contains("Order"),
            "$order should still come from the backing class, got: {order}"
        );
    }

    /// A template whose view name has no backing class is unaffected.
    #[tokio::test]
    async fn an_anonymous_component_gets_no_class_members() {
        let (backend, _dir) = create_psr4_workspace(
            BLADE_COMPONENT_COMPOSER,
            &[
                (
                    "stubs/Illuminate/View/Component.php",
                    ILLUMINATE_COMPONENT_STUB,
                ),
                ("app/Models/Order.php", ORDER_CLASS),
                (
                    "resources/views/components/plain.blade.php",
                    "{{ $order }}\n",
                ),
            ],
        );
        let uri = open_blade_template(&backend, "resources/views/components/plain.blade.php").await;

        assert!(
            blade_undefined_variables(&backend, &uri)
                .iter()
                .any(|m| m.contains("$order")),
            "nothing declares $order in an anonymous component"
        );
    }

    /// A Livewire view gets the component's public properties and the
    /// component instance under the names Livewire binds it to, `$this`
    /// included.
    #[tokio::test]
    async fn a_livewire_view_gets_the_component_scope() {
        let (backend, _dir) = create_psr4_workspace(
            BLADE_COMPONENT_COMPOSER,
            &[
                ("stubs/Livewire/Component.php", LIVEWIRE_COMPONENT_STUB),
                ("app/Models/Order.php", ORDER_CLASS),
                (
                    "app/Livewire/OrderList.php",
                    "<?php\nnamespace App\\Livewire;\n\
                     use App\\Models\\Order;\n\
                     use Livewire\\Component;\n\
                     class OrderList extends Component {\n\
                         public Order $selected;\n\
                         public int $page = 1;\n\
                         public function reload(): void {}\n\
                         public function render() {}\n\
                     }\n",
                ),
                (
                    "resources/views/livewire/order-list.blade.php",
                    "{{ $selected->reference }}\n{{ $page }}\n{{ $_instance }}\n{{ $this->page }}\n{{ $__livewire }}\n",
                ),
            ],
        );
        let uri =
            open_blade_template(&backend, "resources/views/livewire/order-list.blade.php").await;

        let hover = markup_hover_at(&backend, &uri, 0, 7).await;
        assert!(
            hover.contains("App\\Models") && hover.contains("Order"),
            "$selected should be typed from the Livewire class, got: {hover}"
        );
        let instance = markup_hover_at(&backend, &uri, 2, 7).await;
        assert!(
            instance.contains("App\\Livewire") && instance.contains("OrderList"),
            "$_instance is the component itself, got: {instance}"
        );
        let this_member = markup_hover_at(&backend, &uri, 3, 11).await;
        assert!(
            this_member.contains("int"),
            "$this->page reads the component's own property, got: {this_member}"
        );
        // Livewire binds the instance under both of its own names, not
        // just `$this`.
        let aliased = markup_hover_at(&backend, &uri, 4, 7).await;
        assert!(
            aliased.contains("App\\Livewire") && aliased.contains("OrderList"),
            "$__livewire is the component too, got: {aliased}"
        );
        assert!(
            blade_undefined_variables(&backend, &uri).is_empty(),
            "the Livewire scope covers every variable used: {:?}",
            blade_undefined_variables(&backend, &uri)
        );
    }

    /// Livewire renders its view with the component bound to `$this`, so
    /// the view reaches the component's properties, its actions (what
    /// `wire:click` calls), and whatever it inherits.
    #[tokio::test]
    async fn a_livewire_view_resolves_this_to_the_component() {
        let (backend, _dir) = create_psr4_workspace(
            BLADE_COMPONENT_COMPOSER,
            &[
                ("stubs/Livewire/Component.php", LIVEWIRE_COMPONENT_STUB),
                ("app/Models/Order.php", ORDER_CLASS),
                (
                    "app/Livewire/OrderList.php",
                    "<?php\nnamespace App\\Livewire;\n\
                     use App\\Models\\Order;\n\
                     use Livewire\\Component;\n\
                     class OrderList extends Component {\n\
                         public Order $selected;\n\
                         public function reload(): Order { return $this->selected; }\n\
                         public function render() {}\n\
                     }\n",
                ),
                (
                    "resources/views/livewire/order-list.blade.php",
                    "<div wire:click=\"reload\">\n\
                     {{ $this->selected->reference }}\n\
                     {{ $this->reload()->reference }}\n\
                     {{ $this->dispatch('saved') }}\n\
                     </div>\n",
                ),
            ],
        );
        let uri =
            open_blade_template(&backend, "resources/views/livewire/order-list.blade.php").await;

        let property = markup_hover_at(&backend, &uri, 1, 12).await;
        assert!(
            property.contains("Order $selected"),
            "$this->selected is the component's own property, got: {property}"
        );
        let action = markup_hover_at(&backend, &uri, 2, 12).await;
        assert!(
            action.contains("reload") && action.contains("Order"),
            "$this->reload() is a component action, got: {action}"
        );
        let inherited = markup_hover_at(&backend, &uri, 3, 12).await;
        assert!(
            inherited.contains("dispatch"),
            "$this reaches what the component inherits, got: {inherited}"
        );

        // Nothing on `$this` may be reported as a member the component
        // does not have.
        let virtual_php = backend
            .blade_virtual_php(uri.as_str())
            .expect("blade virtual content");
        let mut diags = Vec::new();
        backend.collect_unknown_member_diagnostics(uri.as_str(), &virtual_php, &mut diags);
        assert!(
            diags.is_empty(),
            "the component's own members must resolve: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    /// `$this->` in a Livewire view completes the component's members.
    #[tokio::test]
    async fn completion_on_this_offers_the_component_members() {
        let (backend, _dir) = create_psr4_workspace(
            BLADE_COMPONENT_COMPOSER,
            &[
                ("stubs/Livewire/Component.php", LIVEWIRE_COMPONENT_STUB),
                (
                    "app/Livewire/Counter.php",
                    "<?php\nnamespace App\\Livewire;\n\
                     use Livewire\\Component;\n\
                     class Counter extends Component {\n\
                         public int $count = 0;\n\
                         public function increment(): void {}\n\
                         public function render() {}\n\
                     }\n",
                ),
                (
                    "resources/views/livewire/counter.blade.php",
                    "{{ $this-> }}\n",
                ),
            ],
        );
        let uri = open_blade_template(&backend, "resources/views/livewire/counter.blade.php").await;

        let result = completion_response(
            &backend,
            &uri,
            0,
            10,
            Some(CompletionContext {
                trigger_kind: CompletionTriggerKind::TriggerCharacter,
                trigger_character: Some(">".to_string()),
            }),
        )
        .await;
        let labels: Vec<String> = match result {
            Some(CompletionResponse::CompletionItemList(items)) => {
                items.into_iter().map(|i| i.label).collect()
            }
            Some(CompletionResponse::CompletionList(list)) => {
                list.items.into_iter().map(|i| i.label).collect()
            }
            None => Vec::new(),
        };
        for name in ["count", "increment()", "dispatch($event)"] {
            assert!(
                labels.iter().any(|l| l == name),
                "$this-> should offer {name}: {labels:?}"
            );
        }
        assert!(
            !labels.iter().any(|l| l.starts_with("__blade")),
            "the synthesized wrapper is not a member of the component: {labels:?}"
        );
    }

    /// Go-to-definition on a `$this` member in a Livewire view lands on
    /// the component class, not on the synthesized wrapper.
    #[tokio::test]
    async fn go_to_definition_on_a_this_member_lands_on_the_component() {
        let (backend, _dir) = create_psr4_workspace(
            BLADE_COMPONENT_COMPOSER,
            &[
                ("stubs/Livewire/Component.php", LIVEWIRE_COMPONENT_STUB),
                (
                    "app/Livewire/Counter.php",
                    "<?php\nnamespace App\\Livewire;\n\
                     use Livewire\\Component;\n\
                     class Counter extends Component {\n\
                         public int $count = 0;\n\
                         public function increment(): void {}\n\
                         public function render() {}\n\
                     }\n",
                ),
                (
                    "resources/views/livewire/counter.blade.php",
                    "<button wire:click=\"{{ $this->increment() }}\">{{ $this->count }}</button>\n",
                ),
            ],
        );
        let uri = open_blade_template(&backend, "resources/views/livewire/counter.blade.php").await;

        let target = goto_definition_at(&backend, &uri, 0, 34).await;
        let uri_of = |r: &DefinitionResponse| match r {
            DefinitionResponse::Definition(Definition::Location(l)) => l.uri.to_string(),
            DefinitionResponse::Definition(Definition::LocationList(ls)) => ls[0].uri.to_string(),
            other => panic!("unexpected definition response {other:?}"),
        };
        let target = target.as_ref().map(uri_of).unwrap_or_default();
        assert!(
            target.ends_with("app/Livewire/Counter.php"),
            "increment() is declared on the component, got: {target}"
        );
    }

    /// Wrapping a Livewire view's body in a method must not bury the
    /// imports its `@php` region declares: Laravel compiles those to the
    /// top level of the generated view file.
    #[tokio::test]
    async fn a_livewire_view_still_hoists_its_own_imports() {
        let (backend, _dir) = create_psr4_workspace(
            BLADE_COMPONENT_COMPOSER,
            &[
                ("stubs/Livewire/Component.php", LIVEWIRE_COMPONENT_STUB),
                ("app/Models/Order.php", ORDER_CLASS),
                (
                    "app/Livewire/Counter.php",
                    "<?php\nnamespace App\\Livewire;\n\
                     use Livewire\\Component;\n\
                     class Counter extends Component { public function render() {} }\n",
                ),
                (
                    "resources/views/livewire/counter.blade.php",
                    "@php\nuse App\\Models\\Order;\n$order = new Order();\n@endphp\n\
                     {{ $order->reference }}\n{{ $order->missing() }}\n",
                ),
            ],
        );
        let uri = open_blade_template(&backend, "resources/views/livewire/counter.blade.php").await;

        let virtual_php = backend
            .blade_virtual_php(uri.as_str())
            .expect("blade virtual content");
        let mut diags = Vec::new();
        backend.collect_slow_diagnostics(uri.as_str(), &virtual_php, &mut diags);
        let messages: Vec<String> = diags
            .into_iter()
            .map(|d| message_text(&d.message).to_string())
            .filter(|m| !m.contains("Function e() not found"))
            .collect();
        assert_eq!(
            messages,
            vec!["Method App\\Models\\Order::missing() not found"],
            "the template's own import must still resolve"
        );
    }

    /// A Blade component's view is rendered by the view engine, where
    /// `$this` is *not* the component, so nothing may be invented for it.
    #[tokio::test]
    async fn a_blade_component_view_does_not_bind_this() {
        let (backend, _dir) = component_workspace("{{ $this->label }}\n");
        let uri =
            open_blade_template(&backend, "resources/views/components/order-card.blade.php").await;

        let virtual_php = backend
            .blade_virtual_php(uri.as_str())
            .expect("blade virtual content");
        assert!(
            !virtual_php.contains("__blade_scope_"),
            "a Blade component view must keep the plain function wrapper: {virtual_php}"
        );
    }

    /// Livewire exposes public *properties* only: a public method is an
    /// action, reached through the component instance.
    #[tokio::test]
    async fn a_livewire_method_is_not_a_view_variable() {
        let (backend, _dir) = create_psr4_workspace(
            BLADE_COMPONENT_COMPOSER,
            &[
                ("stubs/Livewire/Component.php", LIVEWIRE_COMPONENT_STUB),
                (
                    "app/Livewire/Counter.php",
                    "<?php\nnamespace App\\Livewire;\n\
                     use Livewire\\Component;\n\
                     class Counter extends Component {\n\
                         public int $count = 0;\n\
                         public function increment(): void {}\n\
                         public function render() {}\n\
                     }\n",
                ),
                (
                    "resources/views/livewire/counter.blade.php",
                    "{{ $count }}{{ $increment }}\n",
                ),
            ],
        );
        let uri = open_blade_template(&backend, "resources/views/livewire/counter.blade.php").await;

        let undefined = blade_undefined_variables(&backend, &uri);
        assert!(
            !undefined.iter().any(|m| m.contains("$count")),
            "a public property is view data: {undefined:?}"
        );
        assert!(
            undefined.iter().any(|m| m.contains("$increment")),
            "a Livewire action is not a view variable: {undefined:?}"
        );
    }

    /// An index component is addressed by its directory alone
    /// (`<x-card>` → `App\View\Components\Card\Card`), a name no
    /// transform of the view name predicts. Only having seen the file
    /// finds it.
    #[tokio::test]
    async fn an_index_component_backs_its_view() {
        let (backend, _dir) = create_psr4_workspace(
            BLADE_COMPONENT_COMPOSER,
            &[
                (
                    "stubs/Illuminate/View/Component.php",
                    ILLUMINATE_COMPONENT_STUB,
                ),
                ("app/Models/Order.php", ORDER_CLASS),
                (
                    "app/View/Components/Card/Card.php",
                    "<?php\nnamespace App\\View\\Components\\Card;\n\
                     use App\\Models\\Order;\n\
                     use Illuminate\\View\\Component;\n\
                     class Card extends Component {\n\
                         public function __construct(public Order $order) {}\n\
                         public function render() {}\n\
                     }\n",
                ),
                (
                    "resources/views/components/card.blade.php",
                    "{{ $order->reference }}\n",
                ),
            ],
        );
        let uri = open_blade_template(&backend, "resources/views/components/card.blade.php").await;

        let hover = markup_hover_at(&backend, &uri, 0, 7).await;
        assert!(
            hover.contains("App\\Models") && hover.contains("Order"),
            "$order should be typed from the index component class, got: {hover}"
        );
        assert!(
            blade_undefined_variables(&backend, &uri).is_empty(),
            "the index component declares $order: {:?}",
            blade_undefined_variables(&backend, &uri)
        );
    }

    /// Every `{{ … }}` compiles to an `echo`, so a guard written inside
    /// one has to narrow the variable it proves — here the component's
    /// own nullable `$countryName`.
    #[tokio::test]
    async fn a_guard_inside_an_interpolation_narrows_the_variable_it_proves() {
        let (backend, _dir) = create_psr4_workspace(
            BLADE_COMPONENT_COMPOSER,
            &[
                (
                    "stubs/Illuminate/View/Component.php",
                    ILLUMINATE_COMPONENT_STUB,
                ),
                (
                    "app/helpers.php",
                    "<?php\nfunction shout(string $value): string { return $value; }\n",
                ),
                (
                    "app/View/Components/Banner.php",
                    "<?php\nnamespace App\\View\\Components;\n\
                     use Illuminate\\View\\Component;\n\
                     class Banner extends Component {\n\
                         public function __construct(public ?string $countryName = null) {}\n\
                         public function render() {}\n\
                     }\n",
                ),
                (
                    "resources/views/components/banner.blade.php",
                    "@php\n\
                     /**\n\
                      * @bladestan-signature\n\
                      * @var string|null $countryName\n\
                      */\n\
                     @endphp\n\
                     {{ $countryName ? shout($countryName) : '' }}\n",
                ),
            ],
        );
        backend.initialized(InitializedParams {}).await;
        let uri =
            open_blade_template(&backend, "resources/views/components/banner.blade.php").await;

        let virtual_php = backend
            .blade_virtual_php(uri.as_str())
            .expect("blade virtual content");
        let mut diags = Vec::new();
        backend.collect_slow_diagnostics(uri.as_str(), &virtual_php, &mut diags);
        let type_errors: Vec<String> = diags
            .into_iter()
            .filter(|d| {
                d.code
                    .as_ref()
                    .is_some_and(|c| matches!(c, Code::String(s) if s == "type_mismatch_argument"))
            })
            .map(|d| message_text(&d.message).to_string())
            .collect();
        assert!(
            type_errors.is_empty(),
            "the truthy arm proves $countryName is a string: {type_errors:?}"
        );
    }

    /// Laravel links a component to its template through the view its
    /// `render()` returns, so a class outside `App\View\Components` still
    /// puts its members in the template's scope.
    #[tokio::test]
    async fn a_component_outside_the_default_namespace_backs_the_view_it_renders() {
        let (backend, dir) = create_psr4_workspace(
            BLADE_COMPONENT_COMPOSER,
            &[
                (
                    "stubs/Illuminate/View/Component.php",
                    ILLUMINATE_COMPONENT_STUB,
                ),
                (
                    "stubs/Illuminate/View/InvokableComponentVariable.php",
                    INVOKABLE_STUB,
                ),
                (
                    "app/Contexts/Webshop/View/Components/Products/Slider.php",
                    "<?php\nnamespace App\\Contexts\\Webshop\\View\\Components\\Products;\n\
                     use Illuminate\\View\\Component;\n\
                     final class Slider extends Component {\n\
                         public readonly string $declared;\n\
                         public function __construct(public readonly int $promoted, public bool $flag = false) {\n\
                             $this->declared = 'x';\n\
                         }\n\
                         public function modifier(): string { return ''; }\n\
                         public function render() { return view('components.products.slider'); }\n\
                     }\n",
                ),
                (
                    "resources/views/components/products/slider.blade.php",
                    "<div class=\"{{ $declared }} {{ $promoted }} {{ $flag }} {{ $modifier() }}\"></div>\n",
                ),
            ],
        );
        let class = "app/Contexts/Webshop/View/Components/Products/Slider.php";
        let source = std::fs::read_to_string(dir.path().join(class)).unwrap();
        open_php_at(&backend, &dir, class, &source).await;
        let uri = open_blade_template(
            &backend,
            "resources/views/components/products/slider.blade.php",
        )
        .await;

        let undefined = blade_undefined_variables(&backend, &uri);
        assert!(
            undefined.is_empty(),
            "the class rendering the view backs it: {undefined:?}"
        );
    }

    /// The same holds for a Livewire component whose view sits outside
    /// `livewire/`: the instance its `render()` returns the view from is
    /// what `$this` is bound to.
    #[tokio::test]
    async fn a_livewire_component_backs_the_view_its_render_returns() {
        let (backend, dir) = create_psr4_workspace(
            BLADE_COMPONENT_COMPOSER,
            &[
                ("stubs/Livewire/Component.php", LIVEWIRE_COMPONENT_STUB),
                (
                    "app/Http/Livewire/AddTestOrder.php",
                    "<?php\nnamespace App\\Http\\Livewire;\n\
                     use Livewire\\Component;\n\
                     class AddTestOrder extends Component {\n\
                         public int $quantity = 1;\n\
                         public function total(): int { return 0; }\n\
                         public function render() { return view('components.customers.add-test-order'); }\n\
                     }\n",
                ),
                (
                    "resources/views/components/customers/add-test-order.blade.php",
                    "{{ $quantity }} {{ $this->total() }}\n",
                ),
            ],
        );
        let class = "app/Http/Livewire/AddTestOrder.php";
        let source = std::fs::read_to_string(dir.path().join(class)).unwrap();
        open_php_at(&backend, &dir, class, &source).await;
        let uri = open_blade_template(
            &backend,
            "resources/views/components/customers/add-test-order.blade.php",
        )
        .await;

        let undefined = blade_undefined_variables(&backend, &uri);
        assert!(
            undefined.is_empty(),
            "the Livewire class rendering the view backs it: {undefined:?}"
        );
        let hover = markup_hover_at(&backend, &uri, 0, 26).await;
        assert!(
            hover.contains("total"),
            "$this is the Livewire component, got: {hover}"
        );
    }
}

<?php

namespace Livewire\Features\SupportValidation;

use function Livewire\invade;
use function Livewire\store;
use Illuminate\Contracts\Support\Arrayable;
use Livewire\Wireable;
use Livewire\Exceptions\MissingRulesException;
use Livewire\Drawer\Utils;
use Illuminate\Validation\ValidationException;
use Illuminate\Support\MessageBag;
use Illuminate\Support\Facades\Validator;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Support\Arr;
use Illuminate\Support\ViewErrorBag;
use Livewire\Form;

trait HandlesValidation
{
    protected $withValidatorCallback;

    protected $rulesFromOutside = [];
    protected $messagesFromOutside = [];
    protected $validationAttributesFromOutside = [];

    public function addRulesFromOutside($rules)
    {}

    public function addMessagesFromOutside($messages)
    {}

    public function addValidationAttributesFromOutside($validationAttributes)
    {}

    public function getErrorBag()
    {}

    public function addError($name, $message)
    {}

    public function setErrorBag($bag)
    {}

    public function resetErrorBag($field = null)
    {}

    public function clearValidation($field = null)
    {}

    public function resetValidation($field = null)
    {}

    public function errorBagExcept($field)
    {}

    public function getRules()
    {}

    protected function getMessages()
    {}

    protected function getValidationAttributes()
    {}

    protected function getValidationCustomValues()
    {}

    public function rulesForModel($name)
    {}

    public function hasRuleFor($dotNotatedProperty)
    {}

    public function ruleWithNumbersReplacedByStars($dotNotatedProperty)
    {}

    public function missingRuleFor($dotNotatedProperty)
    {}

    public function withValidator($callback)
    {}

    protected function checkRuleMatchesProperty($rules, $data)
    {}

    public function validate($rules = null, $messages = [], $attributes = [])
    {}

    protected function isRootComponent()
    {}

    protected function withFormObjectValidators($validator, $validateSelf, $validateForm)
    {}

    public function validateOnly($field, $rules = null, $messages = [], $attributes = [], $dataOverrides = [])
    {}

    protected function filterCollectionDataDownToSpecificKeys($data, $ruleKeys, $fieldKeys)
    {}

    protected function getModelAttributeRuleKeysToShorten($data, $rules)
    {}

    protected function shortenModelAttributesInsideValidator($ruleKeys, $validator)
    {}

    protected function providedOrGlobalRulesMessagesAndAttributes($rules, $messages, $attributes)
    {}

    protected function getDataForValidation($rules)
    {}

    protected function unwrapDataForValidation($data)
    {}

    protected function prepareForValidation($attributes)
    {}
}

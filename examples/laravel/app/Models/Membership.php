<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Attributes\Table;
use Illuminate\Database\Eloquent\Model;

#[Table(name: 'memberships', key: 'uuid', keyType: 'string')]
class Membership extends Model
{
}

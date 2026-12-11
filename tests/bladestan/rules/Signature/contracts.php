<?php

declare(strict_types=1);

namespace SignatureContracts;

use function view;

// Each view rendered with no data, so every variable its contract declares
// is reported missing on the line that renders it, and nothing else is.
// SignatureExtractorTest
view('signature.explicit');
view('signature.explicit-nullable');
view('signature.explicit-union');
view('signature.implicit');
view('signature.implicit-multiline');
view('signature.explicit-over-implicit');
view('signature.in-comment');
view('signature.in-verbatim');
view('signature.real-over-commented');
view('signature.bogus-extends-in-php');
view('signature.docblock-after-content');
view('signature.leading-comment');
view('signature.complex-types');
view('signature.marker-after-description');
view('signature.commented-extends');
// SignatureMergerTest
view('merge.identical');
view('merge.narrow');
view('merge.widen');
view('merge.incompatible');
view('merge.parent-only');

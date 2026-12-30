use strict; use warnings; use Unicode::UCD qw(prop_invmap prop_invlist);
binmode(STDOUT, ":utf8");
for my $p (@ARGV) {
    my ($list, $map, $format, $default) = prop_invmap($p);
    print "PROP $p $format\n";
    for my $i (0..$#$list) { my $v = $map->[$i]; $v = "" unless defined $v; print "$list->[$i] $v\n"; }
}
